// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Zero-Dependency Pure-Rust Azure Support Request Draft & Secret Redaction Kernel (Phase 1: Read-Only Draft Only).
//!
//! Assembles grounded, secret-redacted `Microsoft.Support/supportTickets` (`2024-04-01`) draft
//! payloads, matches official Azure services & problem classifications, and generates Azure Portal
//! deep-links plus Document Picture-in-Picture helper checklists — strictly with
//! `submission_enabled = false` and `execution_authority = false`.

use crate::ontology_catalog::canonical_json_digest;
use serde_json::{json, Value};

pub const AZURE_SUPPORT_API_VERSION: &str = "2024-04-01";
pub const AZURE_PORTAL_SUPPORT_DEEPLINK: &str = "https://portal.azure.com/#create/Microsoft.Support";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportServiceEntry {
    pub id: String,
    pub name: String,
    pub display_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemClassificationEntry {
    pub id: String,
    pub name: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AzureSupportDraftInput {
    pub session_id: String,
    pub turn_index: usize,
    pub user_question: String,
    pub assistant_answer: String,
    pub severity: String,
    pub category: String,
    pub resource_id: String,
    pub service_id: String,
    pub service_display_name: String,
    pub problem_classification_id: String,
    pub problem_classification_name: String,
    pub observed_at_utc: String,
    pub advanced_diagnostic_consent: String, // "Yes" | "No"
    pub preferred_contact_method: String,    // "email" | "phone"
    pub require_24x7_response: bool,
    pub preferred_support_language: String,  // "en-US" | "ko-KR"
    pub problem_start_time: String,          // ISO-8601 UTC
    pub preferred_time_zone: String,         // "Korea Standard Time"
    pub contact_first_name: String,
    pub contact_last_name: String,
    pub contact_email: String,
    pub contact_phone: String,
    pub contact_country: String,             // ISO-3 e.g. "KOR"
    pub additional_emails: Vec<String>,
    pub custom_title: Option<String>,
    pub custom_description: Option<String>,
    pub refinement_instruction: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AzureSupportTicketDraft {
    pub ticket_name: String,
    pub idempotency_key: String,
    pub title: String,
    pub description: String,
    pub severity: String,
    pub category: String,
    pub resource_id: String,
    pub service_id: String,
    pub service_display_name: String,
    pub problem_classification_id: String,
    pub problem_classification_name: String,
    pub advanced_diagnostic_consent: String,
    pub preferred_contact_method: String,
    pub require_24x7_response: bool,
    pub preferred_support_language: String,
    pub problem_start_time: String,
    pub preferred_time_zone: String,
    pub contact_first_name: String,
    pub contact_last_name: String,
    pub contact_email: String,
    pub contact_phone: String,
    pub contact_country: String,
    pub additional_emails: Vec<String>,
    pub completeness_missing_fields: Vec<String>,
    pub ready_for_portal_or_api: bool,
    pub redacted_secret_count: usize,
    pub portal_deeplink: String,
    pub api_put_preview: Value,
    pub submission_enabled: bool,
    pub execution_authority: bool,
}

impl AzureSupportTicketDraft {
    #[must_use]
    pub fn to_json(&self) -> Value {
        json!({
            "schema_version": "fdai-azure-support-draft-v2",
            "api_version": AZURE_SUPPORT_API_VERSION,
            "ticket_name": self.ticket_name,
            "idempotency_key": self.idempotency_key,
            "title": self.title,
            "description": self.description,
            "severity": self.severity,
            "category": self.category,
            "resource_id": self.resource_id,
            "service_id": self.service_id,
            "service_display_name": self.service_display_name,
            "problem_classification_id": self.problem_classification_id,
            "problem_classification_name": self.problem_classification_name,
            "advanced_diagnostic_consent": self.advanced_diagnostic_consent,
            "preferred_contact_method": self.preferred_contact_method,
            "require_24x7_response": self.require_24x7_response,
            "preferred_support_language": self.preferred_support_language,
            "problem_start_time": self.problem_start_time,
            "preferred_time_zone": self.preferred_time_zone,
            "contact": {
                "first_name": self.contact_first_name,
                "last_name": self.contact_last_name,
                "email": self.contact_email,
                "phone": self.contact_phone,
                "country": self.contact_country,
                "additional_emails": self.additional_emails,
            },
            "completeness_missing_fields": self.completeness_missing_fields,
            "ready_for_portal_or_api": self.ready_for_portal_or_api,
            "redacted_secret_count": self.redacted_secret_count,
            "portal_deeplink": self.portal_deeplink,
            "api_put_preview": self.api_put_preview,
            "submission_enabled": false,
            "execution_authority": false,
        })
    }
}

/// Parse an LLM-synthesized JSON block (`{title, description, severity}`) safely, stripping markdown
/// fences and redacting any secrets before returning.
#[must_use]
pub fn parse_llm_support_draft_json(raw: &str) -> Option<(String, String, Option<String>)> {
    let trimmed = raw.trim();
    let start = trimmed.find('{')?;
    let end = trimmed.rfind('}')?;
    if end <= start {
        return None;
    }
    let slice = &trimmed[start..=end];
    let val: Value = serde_json::from_str(slice).ok()?;
    let raw_title = val
        .get("title")
        .or_else(|| val.get("summary"))
        .and_then(Value::as_str)?
        .trim();
    let raw_desc = val
        .get("description")
        .or_else(|| val.get("details"))
        .and_then(Value::as_str)?
        .trim();
    if raw_title.is_empty() || raw_desc.is_empty() {
        return None;
    }
    let (rt, _) = redact_support_payload_secrets(raw_title);
    let (rd, _) = redact_support_payload_secrets(raw_desc);
    let sev = val
        .get("severity")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| matches!(s.as_str(), "minimal" | "moderate" | "critical"));
    Some((
        sanitize_single_line(&rt, 150),
        sanitize_multiline(&rd, 3600),
        sev,
    ))
}

fn sanitize_single_line(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max_chars)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn sanitize_multiline(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|&c| c == '\n' || !c.is_control())
        .take(max_chars)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Deterministically redact PEM private keys, Bearer/JWT tokens, SAS `sig=` / `SharedAccessSignature`,
/// storage `AccountKey=`, `password=` / JSON secrets, and API keys (`sk-`, `ghp_`, `github_pat_`).
#[must_use]
pub fn redact_support_payload_secrets(raw: &str) -> (String, usize) {
    let mut out = String::with_capacity(raw.len());
    let mut count = 0_usize;
    let mut in_pem_block = false;

    for (line_idx, line) in raw.split('\n').enumerate() {
        if line_idx > 0 {
            out.push('\n');
        }
        let line_up = line.to_ascii_uppercase();
        if line_up.contains("BEGIN PRIVATE KEY")
            || line_up.contains("BEGIN RSA PRIVATE KEY")
            || line_up.contains("BEGIN EC PRIVATE KEY")
            || line_up.contains("BEGIN OPENSSH PRIVATE KEY")
        {
            in_pem_block = true;
            count += 1;
            out.push_str("[REDACTED_PEM_PRIVATE_KEY]");
            continue;
        }
        if in_pem_block {
            if line_up.contains("END PRIVATE KEY")
                || line_up.contains("END RSA PRIVATE KEY")
                || line_up.contains("END EC PRIVATE KEY")
                || line_up.contains("END OPENSSH PRIVATE KEY")
            {
                in_pem_block = false;
            }
            continue;
        }
        let mut tokens_out: Vec<String> = Vec::new();
        let mut redact_next = false;
        for tok in line.split(' ') {
            if redact_next {
                redact_next = false;
                if !tok.is_empty() {
                    count += 1;
                    tokens_out.push(String::from("[REDACTED_SECRET]"));
                    continue;
                }
            }
            let low = tok.to_ascii_lowercase();
            let stripped = low.trim_matches(|c: char| matches!(c, '"' | '\'' | ',' | ';'));
            if stripped == "bearer"
                || stripped == "authorization:"
                || stripped == "\"password\":"
                || stripped == "\"secret\":"
                || stripped == "\"apikey\":"
                || stripped == "\"api_key\":"
                || stripped == "\"client_secret\":"
                || stripped == "x-api-key:"
            {
                redact_next = true;
                tokens_out.push(tok.to_string());
                continue;
            }
            let is_secret_token = (low.starts_with("eyj") && tok.matches('.').count() >= 2)
                || low.starts_with("sk-")
                || low.starts_with("ghp_")
                || low.starts_with("github_pat_")
                || low.contains("sharedaccesssignature")
                || low.contains("accountkey=")
                || low.contains("sharedaccesskey=")
                || low.contains("password=")
                || low.contains("pwd=")
                || low.contains("client_secret=")
                || low.contains("api_key=")
                || low.contains("apikey=")
                || low.contains("token=")
                || low.contains("secret=")
                || low.contains("sig=")
                || low.contains("\"password\":")
                || low.contains("\"client_secret\":")
                || low.contains("\"apikey\":");
            if is_secret_token {
                count += 1;
                tokens_out.push(String::from("[REDACTED_SECRET]"));
            } else {
                tokens_out.push(tok.to_string());
            }
        }
        out.push_str(&tokens_out.join(" "));
    }

    (out, count)
}

/// Validate an operator email address strictly (`local@domain.tld`, no whitespace, single `@`).
#[must_use]
pub fn is_valid_support_email(raw: &str) -> bool {
    let s = raw.trim();
    if s.len() < 6 || s.len() > 120 || s.chars().any(char::is_whitespace) || s.chars().any(char::is_control) {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() || domain.contains('@') {
        return false;
    }
    let Some((d_head, d_tail)) = domain.rsplit_once('.') else {
        return false;
    };
    !d_head.is_empty() && d_tail.len() >= 2 && !domain.starts_with('.') && !domain.ends_with('.')
}

/// Extract a concrete Azure ARM resource ID (`/subscriptions/.../resourceGroups/.../providers/...`)
/// mentioned in the chat question or answer so Step 3 auto-fills without manual copying.
#[must_use]
pub fn extract_arm_resource_id_hint(question: &str, answer: &str) -> Option<String> {
    let combined = format!("{question}\n{answer}");
    for tok in combined.split(|c: char| {
        c.is_whitespace() || matches!(c, '`' | '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';')
    }) {
        let low = tok.to_ascii_lowercase();
        if low.starts_with("/subscriptions/")
            && low.contains("/resourcegroups/")
            && low.contains("/providers/")
            && tok.len() <= 260
            && !tok.chars().any(char::is_control)
        {
            return Some(tok.to_string());
        }
    }
    None
}

/// Infer canonical Azure Support service search keywords from Korean/English operational text.
#[must_use]
pub fn infer_support_service_keywords(prompt: &str, answer: &str) -> Vec<&'static str> {
    let combined = format!("{} {}", prompt, answer);
    let low = combined.to_ascii_lowercase();
    let mut out: Vec<&'static str> = Vec::new();
    let rules: &[(&[&str], &[&str])] = &[
        (
            &["aks", "kubernetes", "파드", "pod", "주문서비스", "클러스터", "kubectl", "node pool"],
            &["kubernetes", "aks"],
        ),
        (
            &["firewall", "방화벽", "afw"],
            &["azure firewall", "firewall"],
        ),
        (
            &["private endpoint", "프라이빗", "private link"],
            &["private link", "virtual network"],
        ),
        (
            &["vnet", "cidr", "피어링", "peering", "서브넷", "subnet", "nsg", "네트워크"],
            &["virtual network", "network"],
        ),
        (
            &["postgres", "postgresql", "포스트그레스"],
            &["postgresql", "database"],
        ),
        (
            &["key vault", "키볼트", "secret-store"],
            &["key vault"],
        ),
        (
            &["openai", "foundry", "gpt", "llm"],
            &["azure openai", "ai foundry", "cognitive"],
        ),
        (
            &["quota", "한도", "vcore", "limit"],
            &["service and subscription limits", "quota"],
        ),
        (
            &["billing", "비용", "청구", "cost", "invoice"],
            &["billing", "cost management"],
        ),
        (
            &["vm", "가상머신", "vmss"],
            &["virtual machine"],
        ),
    ];
    for (triggers, targets) in rules {
        if triggers.iter().any(|t| combined.contains(t) || low.contains(t)) {
            for kw in *targets {
                if !out.contains(kw) {
                    out.push(kw);
                }
            }
        }
    }
    if out.is_empty() {
        out.push("virtual network");
        out.push("monitor");
    }
    out
}

/// Match the best official `Microsoft.Support/services` entry for the chat diagnosis.
#[must_use]
pub fn match_best_support_service<'a>(
    services: &'a [SupportServiceEntry],
    prompt: &str,
    answer: &str,
) -> Option<&'a SupportServiceEntry> {
    let keywords = infer_support_service_keywords(prompt, answer);
    for kw in &keywords {
        if let Some(found) = services
            .iter()
            .find(|s| s.display_name.to_ascii_lowercase().contains(kw))
        {
            return Some(found);
        }
    }
    services.first()
}

/// Match the best `problemClassifications` entry for a matched service.
#[must_use]
pub fn match_best_problem_classification<'a>(
    classifications: &'a [ProblemClassificationEntry],
    prompt: &str,
    answer: &str,
) -> Option<&'a ProblemClassificationEntry> {
    let combined_low = format!("{} {}", prompt, answer).to_ascii_lowercase();
    let hints: &[&str] = &[
        "connectivity",
        "network",
        "peering",
        "stopped",
        "unavailable",
        "pod",
        "crash",
        "cluster",
        "configuration",
        "performance",
        "quota",
        "billing",
    ];
    let mut best: Option<(&ProblemClassificationEntry, usize)> = None;
    for pc in classifications {
        let dl = pc.display_name.to_ascii_lowercase();
        let mut score = 0_usize;
        for h in hints {
            if combined_low.contains(h) && dl.contains(h) {
                score += 2;
            }
        }
        if dl.contains("general") || dl.contains("connectivity") || dl.contains("availability") {
            score += 1;
        }
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((pc, score));
        }
    }
    best.map(|(pc, _)| pc)
}

/// Build a constitutional, secret-redacted, read-only Azure Support Ticket Draft (`submission_enabled = false`)
/// covering all 4 steps of `https://portal.azure.com/#create/Microsoft.Support`.
#[must_use]
pub fn build_azure_support_ticket_draft(input: &AzureSupportDraftInput) -> AzureSupportTicketDraft {
    let (redacted_q, c1) = redact_support_payload_secrets(&input.user_question);
    let (redacted_a, c2) = redact_support_payload_secrets(&input.assistant_answer);
    let (redacted_res, c3) = redact_support_payload_secrets(&input.resource_id);
    let mut total_redacted = c1 + c2 + c3;

    let severity = match input.severity.trim().to_ascii_lowercase().as_str() {
        "minimal" | "moderate" | "critical" => input.severity.trim().to_ascii_lowercase(),
        _ => String::from("minimal"),
    };
    let category = match input.category.trim().to_ascii_lowercase().as_str() {
        "technical" | "billing" | "quota" | "subscription_management" => {
            input.category.trim().to_ascii_lowercase()
        }
        _ => String::from("technical"),
    };
    let advanced_diagnostic_consent = if input
        .advanced_diagnostic_consent
        .trim()
        .eq_ignore_ascii_case("no")
    {
        String::from("No")
    } else {
        String::from("Yes")
    };
    let preferred_contact_method = if input
        .preferred_contact_method
        .trim()
        .eq_ignore_ascii_case("phone")
    {
        String::from("phone")
    } else {
        String::from("email")
    };
    let preferred_support_language = match input.preferred_support_language.trim() {
        "en-US" | "ko-KR" | "ja-JP" => input.preferred_support_language.trim().to_string(),
        _ => String::from("ko-KR"),
    };
    let preferred_time_zone = {
        let tz = sanitize_single_line(&input.preferred_time_zone, 64);
        if tz.is_empty() {
            String::from("Korea Standard Time")
        } else {
            tz
        }
    };
    let observed = sanitize_single_line(&input.observed_at_utc, 40);
    let problem_start_time = {
        let pst = sanitize_single_line(&input.problem_start_time, 40);
        if pst.is_empty() {
            if observed.is_empty() {
                String::from("2026-01-01T00:00:00Z")
            } else {
                observed.clone()
            }
        } else {
            pst
        }
    };

    let clean_q = sanitize_single_line(&redacted_q, 120);
    let title_capped: String = if let Some(ref ct) = input.custom_title {
        let (rct, c_ct) = redact_support_payload_secrets(ct);
        total_redacted += c_ct;
        let s = sanitize_single_line(&rct, 150);
        if s.is_empty() {
            format!("[FDAI] {clean_q}")
        } else {
            s
        }
    } else if clean_q.is_empty() {
        String::from("[FDAI] Azure Operational Support Investigation")
    } else {
        format!("[FDAI] {clean_q}")
    }
    .chars()
    .take(150)
    .collect();

    let clean_res = {
        let provided = sanitize_single_line(&redacted_res, 260);
        if provided.is_empty() {
            extract_arm_resource_id_hint(&redacted_q, &redacted_a).unwrap_or_default()
        } else {
            provided
        }
    };
    let clean_ans = sanitize_multiline(&redacted_a, 2400);
    let extra_req_line = input
        .refinement_instruction
        .as_deref()
        .map(|s| {
            let (rs, _) = redact_support_payload_secrets(s);
            sanitize_single_line(&rs, 240)
        })
        .filter(|s| !s.is_empty());

    let desc_capped: String = if let Some(ref cd) = input.custom_description {
        let (rcd, c_cd) = redact_support_payload_secrets(cd);
        total_redacted += c_cd;
        sanitize_multiline(&rcd, 3900)
    } else {
        let extra_bullet = extra_req_line
            .as_ref()
            .map(|r| format!("\n- **추가 확인 요청 사항**: {r}"))
            .unwrap_or_default();
        format!(
            "1. 문의 목적 및 배경 (Purpose & Operational Context)\n\
             - 운영 점검 중 확인된 아래 사항에 대해 공식 기술 검증 및 안전한 조치 가이드를 요청드립니다.\n\
             - 핵심 문의: {clean_q}\n\
             - 확인/발생 시각(UTC): {problem_start_time}\n\
             - 대상 리소스: {}\n\n\
             2. 관측된 사실 및 실측 근거 (Observed Technical Facts)\n\
             {}\n\n\
             3. 사전 자체 점검 완료 사항 (Self-Diagnostics Completed)\n\
             - Azure 구독 온톨로지 원장 및 읽기 전용 상태 점검을 완료했으며, 민감정보(토큰·키) {total_redacted}건은 자동 마스킹했습니다.\n\
             - 참조 세션: {}#turn-{}\n\n\
             4. Microsoft 지원팀 확인·안내 요청 사항 (Requested Guidance)\n\
             - 위 관측 결과의 정확한 원인 및 서비스 영향 여부 확인\n\
             - 운영 환경에 안전하게 적용할 수 있는 공식 단계별 조치 절차 및 사전 체크리스트 안내{extra_bullet}",
            if clean_res.is_empty() {
                "(구독 내 관련 리소스 - 포털에서 선택 예정)"
            } else {
                &clean_res
            },
            if clean_ans.is_empty() {
                "(관측된 증상 및 오류 메시지를 입력해 주세요)"
            } else {
                &clean_ans
            },
            sanitize_single_line(&input.session_id, 64),
            input.turn_index,
        )
        .chars()
        .take(3900)
        .collect()
    };

    let contact_first_name = sanitize_single_line(&input.contact_first_name, 64);
    let contact_last_name = sanitize_single_line(&input.contact_last_name, 64);
    let contact_email = sanitize_single_line(&input.contact_email, 120);
    let contact_phone = sanitize_single_line(&input.contact_phone, 32);
    let contact_country = {
        let c = sanitize_single_line(&input.contact_country, 8).to_ascii_uppercase();
        if c.len() == 3 && c.chars().all(|ch| ch.is_ascii_alphabetic()) {
            c
        } else {
            String::from("KOR")
        }
    };
    let additional_emails: Vec<String> = input
        .additional_emails
        .iter()
        .map(|e| sanitize_single_line(e, 120))
        .filter(|e| is_valid_support_email(e))
        .take(5)
        .collect();

    let service_id = sanitize_single_line(&input.service_id, 220);
    let service_display_name = sanitize_single_line(&input.service_display_name, 120);
    let pc_id = sanitize_single_line(&input.problem_classification_id, 260);
    let pc_name = sanitize_single_line(&input.problem_classification_name, 160);

    // Mandatory `*` field audit matching https://portal.azure.com/#create/Microsoft.Support Steps 1..4
    let mut missing = Vec::new();
    if title_capped.trim().is_empty() {
        missing.push(String::from("title"));
    }
    if desc_capped.trim().is_empty() {
        missing.push(String::from("description"));
    }
    if service_id.is_empty() {
        missing.push(String::from("serviceId"));
    }
    if pc_id.is_empty() {
        missing.push(String::from("problemClassificationId"));
    }
    if contact_first_name.is_empty() {
        missing.push(String::from("contact.firstName"));
    }
    if contact_last_name.is_empty() {
        missing.push(String::from("contact.lastName"));
    }
    if !is_valid_support_email(&contact_email) {
        missing.push(String::from("contact.primaryEmailAddress"));
    }
    if preferred_contact_method == "phone" && contact_phone.is_empty() {
        missing.push(String::from("contact.phoneNumber"));
    }
    let ready_for_portal_or_api = missing.is_empty();

    let digest = canonical_json_digest(&json!({
        "session_id": input.session_id,
        "turn_index": input.turn_index,
        "title": title_capped,
        "service_id": service_id,
        "resource_id": clean_res,
    }));
    // The digest begins with its method and a colon, which Azure refuses in a name.
    let short_hash: String = digest.rsplit(':').next().unwrap_or_default().chars().take(12).collect();
    let ticket_name = format!("fdai-sup-{short_hash}");
    let idempotency_key = format!("idem-support-{short_hash}");

    let mut contact_json = json!({
        "firstName": if contact_first_name.is_empty() { "<REQUIRED_FIRST_NAME>" } else { &contact_first_name },
        "lastName": if contact_last_name.is_empty() { "<REQUIRED_LAST_NAME>" } else { &contact_last_name },
        "preferredContactMethod": preferred_contact_method,
        "primaryEmailAddress": if contact_email.is_empty() { "<REQUIRED_EMAIL>" } else { &contact_email },
        "preferredTimeZone": preferred_time_zone,
        "country": contact_country,
        "preferredSupportLanguage": preferred_support_language
    });
    if let Some(cobj) = contact_json.as_object_mut() {
        if !contact_phone.is_empty() {
            cobj.insert(String::from("phoneNumber"), json!(contact_phone));
        }
        if !additional_emails.is_empty() {
            cobj.insert(String::from("additionalEmailAddresses"), json!(additional_emails));
        }
    }

    let mut api_props = json!({
        "title": title_capped,
        "description": desc_capped,
        "severity": severity,
        "serviceId": service_id,
        "problemClassificationId": pc_id,
        "problemStartTime": problem_start_time,
        "require24X7Response": input.require_24x7_response,
        "advancedDiagnosticConsent": advanced_diagnostic_consent,
        "contactDetails": contact_json
    });
    if !clean_res.is_empty() && category == "technical" {
        if let Some(obj) = api_props.as_object_mut() {
            obj.insert(
                String::from("technicalTicketDetails"),
                json!({ "resourceId": clean_res }),
            );
        }
    } else if category == "quota" {
        if let Some(obj) = api_props.as_object_mut() {
            obj.insert(
                String::from("quotaTicketDetails"),
                json!({
                    "quotaChangeRequestSubType": "Compute",
                    "quotaChangeRequestVersion": "1.0",
                    "quotaChangeRequests": [
                        {
                            "region": "westus3",
                            "payload": "{\"SKU\":\"<SPECIFY_SKU>\",\"NewLimit\":0}"
                        }
                    ]
                }),
            );
        }
    }

    let api_put_preview = json!({
        "method": "PUT",
        "endpoint_template": format!(
            "https://management.azure.com/subscriptions/{{subscriptionId}}/providers/Microsoft.Support/supportTickets/{ticket_name}?api-version={AZURE_SUPPORT_API_VERSION}"
        ),
        "submission_enabled": false,
        "execution_authority": false,
        "body": {
            "properties": api_props
        }
    });

    AzureSupportTicketDraft {
        ticket_name,
        idempotency_key,
        title: title_capped,
        description: desc_capped,
        severity,
        category,
        resource_id: clean_res,
        service_id,
        service_display_name,
        problem_classification_id: pc_id,
        problem_classification_name: pc_name,
        advanced_diagnostic_consent,
        preferred_contact_method,
        require_24x7_response: input.require_24x7_response,
        preferred_support_language,
        problem_start_time,
        preferred_time_zone,
        contact_first_name,
        contact_last_name,
        contact_email,
        contact_phone,
        contact_country,
        additional_emails,
        completeness_missing_fields: missing,
        ready_for_portal_or_api,
        redacted_secret_count: total_redacted,
        portal_deeplink: AZURE_PORTAL_SUPPORT_DEEPLINK.to_string(),
        api_put_preview,
        submission_enabled: false,
        execution_authority: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn azure_takes_the_name_of_a_request() {
        let draft = |title: &str| build_azure_support_ticket_draft(&AzureSupportDraftInput { custom_title: Some(title.into()), ..AzureSupportDraftInput::default() }).ticket_name;
        let name = draft("a");
        assert!(name.len() == 21 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "{name}");
        assert_ne!(name, draft("b"));
    }

    #[test]
    fn azure_support_ticket_draft_redaction_matching_and_readonly_invariants() {
        let (clean, cnt) = redact_support_payload_secrets(
            "Error with Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.sig123 and AccountKey=abc123== and sk-secret99",
        );
        assert!(cnt >= 3);
        assert!(!clean.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(!clean.contains("AccountKey=abc123"));
        assert!(!clean.contains("sk-secret99"));
        assert!(clean.contains("[REDACTED_SECRET]"));

        let services = vec![
            SupportServiceEntry {
                id: String::from("/providers/Microsoft.Support/services/svc-net"),
                name: String::from("svc-net"),
                display_name: String::from("Virtual Network"),
            },
            SupportServiceEntry {
                id: String::from("/providers/Microsoft.Support/services/svc-aks"),
                name: String::from("svc-aks"),
                display_name: String::from("Azure Kubernetes Service (AKS)"),
            },
        ];
        let matched_aks = match_best_support_service(
            &services,
            "주문서비스 pod 문제 없나?",
            "aks-store-demo Stopped",
        )
        .expect("AKS matched");
        assert_eq!(matched_aks.name, "svc-aks");

        let matched_vnet = match_best_support_service(&services, "VNet CIDR 겹침 점검", "14 pairs")
            .expect("VNet matched");
        assert_eq!(matched_vnet.name, "svc-net");

        // LLM JSON draft parser strips fences & redacts secrets
        let parsed = parse_llm_support_draft_json(
            "```json\n{\"title\":\"VNet CIDR Overlap\",\"description\":\"Details with sk-secret123\",\"severity\":\"moderate\"}\n```",
        )
        .expect("llm json parsed");
        assert_eq!(parsed.0, "VNet CIDR Overlap");
        assert!(!parsed.1.contains("sk-secret123"));
        assert_eq!(parsed.2.as_deref(), Some("moderate"));

        // Complete 4-step draft (all mandatory Azure Portal fields populated)
        let draft = build_azure_support_ticket_draft(&AzureSupportDraftInput {
            session_id: String::from("conv-1796010828970"),
            turn_index: 0,
            user_question: String::from("VNet CIDR 겹침 14쌍 및 PE 끊김 점검 Bearer eyJ1.eyJ2.sig3"),
            assistant_answer: String::from("VNet 20건 중 CIDR 중복 14쌍 확인."),
            severity: String::from("moderate"),
            category: String::from("technical"),
            resource_id: String::from("/subscriptions/0000/resourceGroups/rg-net/providers/Microsoft.Network/virtualNetworks/vnet-a"),
            service_id: matched_vnet.id.clone(),
            service_display_name: matched_vnet.display_name.clone(),
            problem_classification_id: String::from("/providers/Microsoft.Support/services/svc-net/problemClassifications/pc-1"),
            problem_classification_name: String::from("Connectivity / VNet Peering"),
            observed_at_utc: String::from("2026-11-30T05:00:00Z"),
            advanced_diagnostic_consent: String::from("Yes"),
            preferred_contact_method: String::from("email"),
            require_24x7_response: false,
            preferred_support_language: String::from("en-US"),
            problem_start_time: String::from("2026-11-30T03:00:00Z"),
            preferred_time_zone: String::from("Korea Standard Time"),
            contact_first_name: String::from("Operator"),
            contact_last_name: String::from("Admin"),
            contact_email: String::from("ops@example.com"),
            contact_phone: String::new(),
            contact_country: String::from("KOR"),
            additional_emails: vec![String::from("team@example.com")],
            custom_title: None,
            custom_description: None,
            refinement_instruction: None,
        });
        assert!(!draft.submission_enabled);
        assert!(!draft.execution_authority);
        assert!(draft.ready_for_portal_or_api);
        assert!(draft.completeness_missing_fields.is_empty());
        assert_eq!(draft.portal_deeplink, "https://portal.azure.com/#create/Microsoft.Support");
        assert_eq!(draft.redacted_secret_count, 1);
        assert!(!draft.title.contains("eyJ1.eyJ2"));
        let j = draft.to_json();
        assert_eq!(j["submission_enabled"], false);
        assert_eq!(j["execution_authority"], false);
        assert_eq!(j["api_put_preview"]["body"]["properties"]["problemStartTime"], "2026-11-30T03:00:00Z");
        assert_eq!(j["api_put_preview"]["body"]["properties"]["advancedDiagnosticConsent"], "Yes");
        assert_eq!(j["api_put_preview"]["body"]["properties"]["contactDetails"]["preferredSupportLanguage"], "en-US");
    }

    #[test]
    fn azure_support_wave8_adversarial_invariants() {
        // RT-W8-01: PEM private key, SAS SharedAccessSignature, JSON password/secret redaction
        let pem = "Header\n-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcw\n-----END PRIVATE KEY-----\n{\"password\":\"s3cr3t\"}\nSharedAccessSignature=sv=2024&sig=abc";
        let (clean, cnt) = redact_support_payload_secrets(pem);
        assert!(cnt >= 3);
        assert!(!clean.contains("MIIEvQIBADAN"));
        assert!(!clean.contains("s3cr3t"));
        assert!(!clean.contains("sig=abc"));

        // RT-W8-16: Strict email validation rejects malformed addresses
        assert!(is_valid_support_email("ops.team@contoso.com"));
        assert!(!is_valid_support_email("@"));
        assert!(!is_valid_support_email("user@localhost"));
        assert!(!is_valid_support_email("bad email@contoso.com"));

        // RT-W8-11: ARM resource ID auto-extraction from conversation text
        let extracted = extract_arm_resource_id_hint(
            "AKS 점검",
            "대상 `/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-lab/providers/Microsoft.ContainerService/managedClusters/aks-store-demo` 확인",
        );
        assert_eq!(
            extracted.as_deref(),
            Some("/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg-lab/providers/Microsoft.ContainerService/managedClusters/aks-store-demo")
        );

        // RT-W8-15: Quota category emits quotaTicketDetails skeleton
        let qdraft = build_azure_support_ticket_draft(&AzureSupportDraftInput {
            session_id: String::from("conv-q"),
            turn_index: 0,
            user_question: String::from("vCore quota increase"),
            assistant_answer: String::from("Need quota increase"),
            severity: String::from("minimal"),
            category: String::from("quota"),
            resource_id: String::new(),
            service_id: String::from("/providers/Microsoft.Support/services/quota"),
            service_display_name: String::from("Quota"),
            problem_classification_id: String::from("/providers/Microsoft.Support/services/quota/problemClassifications/1"),
            problem_classification_name: String::from("Compute"),
            observed_at_utc: String::from("2026-11-30T05:00:00Z"),
            advanced_diagnostic_consent: String::from("Yes"),
            preferred_contact_method: String::from("email"),
            require_24x7_response: false,
            preferred_support_language: String::from("en-US"),
            problem_start_time: String::from("2026-11-30T05:00:00Z"),
            preferred_time_zone: String::from("UTC"),
            contact_first_name: String::from("A"),
            contact_last_name: String::from("B"),
            contact_email: String::from("bad@invalid"),
            contact_phone: String::new(),
            contact_country: String::from("KOR"),
            additional_emails: Vec::new(),
            custom_title: None,
            custom_description: None,
            refinement_instruction: Some(String::from("이 작업을 수행하려면 어떤 권한이 필요한지도 포함시켜줘")),
        });
        assert!(qdraft.api_put_preview["body"]["properties"]["quotaTicketDetails"].is_object());
        assert!(qdraft.description.contains("어떤 권한이 필요한지도"));
        assert_eq!(qdraft.severity, "minimal");
        assert!(qdraft
            .completeness_missing_fields
            .iter()
            .any(|m| m == "contact.primaryEmailAddress"));
    }
}

