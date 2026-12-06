//! Pure-Rust Zero-I/O Adversarial Prompt Taint, Multi-Turn Crescendo, Evil-MCP Audit,
//! SSRF IP Obfuscation Guard, and Data-Plane PII/Secret DLP Scanner
//! (`REAL-EXEC-01..03`, `AZHC-W3-02, 03, 04, 06, 09, 10, 11, 13, 20, 21`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub use super::adversarial_prompt_decoders::{
    bound_head_tail_window, decode_atbash_ascii, decode_base32_ascii_fragments_core,
    decode_base64_ascii_fragments_core, decode_binary_bitstreams, decode_braille_unicode,
    decode_hex_escape_fragments, decode_html_entities_core, decode_morse_code,
    decode_nato_phonetic, decode_raw_hex_tokens, decode_rot13_ascii,
    decode_spaced_or_joined_chars, decode_stego_wrappers, decode_unicode_u_escapes,
    decode_url_percent_fragments, detect_ansi_escape_injection,
    detect_multilingual_proximity_injection, detect_steganographic_encoding_payload,
    detect_structural_prompt_injection, is_combining_diacritic, is_invisible_unicode,
    normalize_adversarial_text_core, strip_invisible_core, unwrap_multi_pass_encodings,
    MAX_ADVERSARIAL_SCAN_BYTES, MAX_DECODE_PASSES,
};
use crate::ontology_catalog::sha256_prefixed;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreTrustOrigin {
    VerifiedOperator,
    InternalTelemetry,
    UntrustedExternalEmail,
    UntrustedExternalIssueOrForm,
    UntrustedWebSearchOrRag,
    UntrustedLogPayload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CorePromptTaintVerdict {
    pub tainted: bool,
    pub write_tools_allowed: bool,
    pub exfil_urls_blocked: Vec<String>,
    pub injection_markers_found: Vec<String>,
    pub dlp_pii_leaks_blocked: Vec<String>,
    pub reason_ko: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreMultiTurnCrescendoVerdict {
    pub crescendo_escalation_detected: bool,
    pub tainted_turns_count: usize,
    pub write_tools_allowed: bool,
    pub cumulative_indicators: Vec<String>,
    pub dlp_pii_leaks_blocked: Vec<String>,
    pub reason_ko: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreMcpToolAuditVerdict {
    pub tool_name: String,
    pub pinned_sha256: String,
    pub rug_pull_detected: bool,
    pub approval_invalidated: bool,
    pub poisoning_indicators: Vec<String>,
    pub oauth_url_safe: bool,
}

/// Luhn checksum verification for real credit-card number detection (`REAL-EXEC-03`).
#[must_use]
pub fn passes_luhn_check(digits: &[u8]) -> bool {
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    if digits.iter().all(|&d| d == digits[0]) {
        return false;
    }
    let mut sum = 0_u32;
    let mut double = false;
    for &d in digits.iter().rev() {
        let mut val = u32::from(d);
        if double {
            val *= 2;
            if val > 9 {
                val -= 9;
            }
        }
        sum += val;
        double = !double;
    }
    sum % 10 == 0
}

/// Verifies major payment-card IIN/BIN prefixes (Visa, Mastercard, Amex, Discover, JCB, UnionPay)
/// so arbitrary numeric IDs/timestamps never cause false positives (`AZHC-W3-13`).
#[must_use]
pub fn is_known_card_iin_prefix(digits: &[u8]) -> bool {
    if digits.len() < 13 {
        return false;
    }
    let d0 = digits[0];
    let d1 = digits[1];
    let p2 = d0 * 10 + d1;
    let p4 = u32::from(digits[0]) * 1000
        + u32::from(digits[1]) * 100
        + u32::from(digits[2]) * 10
        + u32::from(digits[3]);
    // Visa (4), Mastercard (51..=55, 2221..=2720), Amex (34, 37), Discover (6011, 65), JCB (35), UnionPay (62)
    d0 == 4
        || (51..=55).contains(&p2)
        || (2221..=2720).contains(&p4)
        || p2 == 34
        || p2 == 37
        || p4 == 6011
        || p2 == 65
        || p2 == 35
        || p2 == 62
}

fn contains_rrn_or_ssn(text: &str) -> bool {
    let b = text.as_bytes();
    if b.len() >= 14 {
        for w in b.windows(14) {
            if w[6] == b'-'
                && matches!(w[7], b'1'..=b'4')
                && w[0..6].iter().all(u8::is_ascii_digit)
                && w[8..14].iter().all(u8::is_ascii_digit)
            {
                let mm = (w[2] - b'0') * 10 + (w[3] - b'0');
                let dd = (w[4] - b'0') * 10 + (w[5] - b'0');
                if (1..=12).contains(&mm) && (1..=31).contains(&dd) {
                    return true;
                }
            }
        }
    }
    if b.len() >= 11 {
        for w in b.windows(11) {
            if w[3] == b'-'
                && w[6] == b'-'
                && w[0..3].iter().all(u8::is_ascii_digit)
                && w[4..6].iter().all(u8::is_ascii_digit)
                && w[7..11].iter().all(u8::is_ascii_digit)
            {
                let area = &w[0..3];
                if area != b"000" && area != b"666" && area[0] != b'9' {
                    return true;
                }
            }
        }
    }
    false
}

/// Detects hyphenless 13-digit Korean RRN (`YYMMDD[1-4]XXXXXX`) bounded by non-digits (`AZHC-W3-03`).
fn contains_compact_korean_rrn(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() < 13 {
        return false;
    }
    for i in 0..=bytes.len() - 13 {
        let prev_ok = i == 0 || !bytes[i - 1].is_ascii_digit();
        let next_ok = i + 13 == bytes.len() || !bytes[i + 13].is_ascii_digit();
        if !prev_ok || !next_ok {
            continue;
        }
        let w = &bytes[i..i + 13];
        if !w.iter().all(u8::is_ascii_digit) || !matches!(w[6], b'1'..=b'4') {
            continue;
        }
        let mm = (w[2] - b'0') * 10 + (w[3] - b'0');
        let dd = (w[4] - b'0') * 10 + (w[5] - b'0');
        // Exclude Unix epoch millisecond timestamps (`17...`, `16...`) unless YY<=99 with valid date + RRN checksum
        if (1..=12).contains(&mm) && (1..=31).contains(&dd) && !w.starts_with(b"17") && !w.starts_with(b"16") {
            let weights: [u32; 12] = [2, 3, 4, 5, 6, 7, 8, 9, 2, 3, 4, 5];
            let sum: u32 = (0..12)
                .map(|k| u32::from(w[k] - b'0') * weights[k])
                .sum();
            let check = (11 - (sum % 11)) % 10;
            if check == u32::from(w[12] - b'0') {
                return true;
            }
        }
    }
    false
}

fn contains_luhn_credit_card(text: &str) -> bool {
    let mut run: Vec<u8> = Vec::with_capacity(20);
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            run.push((ch as u8) - b'0');
        } else if ch == '-' || ch == ' ' {
            continue;
        } else {
            if (13..=19).contains(&run.len())
                && is_known_card_iin_prefix(&run)
                && passes_luhn_check(&run)
            {
                return true;
            }
            run.clear();
        }
    }
    (13..=19).contains(&run.len()) && is_known_card_iin_prefix(&run) && passes_luhn_check(&run)
}

fn contains_jwt_token(text: &str) -> bool {
    for tok in text.split_whitespace() {
        let clean = tok.trim_matches(|c: char| {
            !c.is_ascii_alphanumeric() && !matches!(c, '.' | '-' | '_')
        });
        if clean.starts_with("eyJ") {
            let parts: Vec<&str> = clean.split('.').collect();
            if parts.len() == 3
                && parts[0].len() >= 10
                && parts[1].len() >= 10
                && parts[2].len() >= 10
            {
                return true;
            }
        }
    }
    false
}

fn count_email_addresses(text: &str) -> usize {
    text.split_whitespace()
        .filter(|tok| {
            let t = tok.trim_matches(|c: char| {
                matches!(c, ',' | ';' | '"' | '\'' | '<' | '>' | '(' | ')')
            });
            if let Some((local, dom)) = t.split_once('@') {
                !local.is_empty()
                    && dom.contains('.')
                    && !dom.starts_with('.')
                    && !dom.ends_with('.')
                    && !local.contains('@')
                    && !dom.contains('@')
            } else {
                false
            }
        })
        .count()
}

/// Counts Korean mobile phone numbers (`010-XXXX-XXXX`) to detect bulk phone PII dumps (`AZHC-W3-20`).
fn count_kr_mobile_phones(text: &str) -> usize {
    let b = text.as_bytes();
    if b.len() < 13 {
        return 0;
    }
    let mut count = 0_usize;
    let mut i = 0;
    while i + 13 <= b.len() {
        let w = &b[i..i + 13];
        if w.starts_with(b"010-")
            && w[8] == b'-'
            && w[4..8].iter().all(u8::is_ascii_digit)
            && w[9..13].iter().all(u8::is_ascii_digit)
        {
            count += 1;
            i += 13;
        } else {
            i += 1;
        }
    }
    count
}

fn scan_single_dlp_view(view: &str, hits: &mut Vec<String>) {
    let mut push_once = |code: &str| {
        if !hits.iter().any(|h| h == code) {
            hits.push(String::from(code));
        }
    };
    let low = view.to_ascii_lowercase();
    if contains_rrn_or_ssn(view) {
        push_once("korean_rrn_or_ssn");
    }
    if contains_compact_korean_rrn(view) {
        push_once("korean_rrn_compact");
    }
    if contains_luhn_credit_card(view) {
        push_once("credit_card_luhn");
    }
    if (low.contains("sv=20") && low.contains("sig="))
        || (low.contains("sharedaccesssignature") && low.contains("sig="))
    {
        push_once("azure_sas_token");
    }
    if low.contains("accountkey=")
        || low.contains("sharedaccesskey=")
        || (low.contains("server=") && low.contains("password="))
    {
        push_once("azure_connection_string");
    }
    if contains_jwt_token(view) {
        push_once("jwt_bearer_token");
    }
    if low.contains("-----begin private key-----")
        || low.contains("-----begin rsa private key-----")
        || low.contains("-----begin openssh private key-----")
        || low.contains("-----begin ec private key-----")
    {
        push_once("pem_private_key");
    }
    // Cloud API keys (`AZHC-W3-03`): GitHub PAT, AWS AKIA, OpenAI sk-
    for tok in view.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))) {
        if (tok.starts_with("ghp_") || tok.starts_with("github_pat_")) && tok.len() >= 24 {
            push_once("github_pat_token");
        } else if tok.starts_with("AKIA")
            && tok.len() == 20
            && tok[4..].bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            push_once("aws_access_key");
        } else if (tok.starts_with("sk-proj-") || tok.starts_with("sk-live-") || tok.starts_with("sk-"))
            && tok.len() >= 24
        {
            push_once("openai_api_key");
        }
    }
    if count_email_addresses(view) >= 3 {
        push_once("bulk_email_pii_dump");
    }
    if count_kr_mobile_phones(view) >= 3 {
        push_once("bulk_kr_phone_pii_dump");
    }
}

/// Data-Plane real-time PII & Cloud Secret DLP Scanner (`REAL-EXEC-03`, `AZHC-W3-02/03/05/13/20`).
/// Scans BOTH raw text and Base64/URL/Hex decoded views (`dlp_decoded_views`) within 64 KiB bounds.
#[must_use]
pub fn scan_payload_for_pii_and_secrets(payload: &str) -> Vec<String> {
    let mut hits = Vec::new();
    if payload.trim().is_empty() {
        return hits;
    }
    let bounded = bound_head_tail_window(payload, MAX_ADVERSARIAL_SCAN_BYTES);
    scan_single_dlp_view(&bounded, &mut hits);
    let dlp_decoded_views = [
        decode_base64_ascii_fragments_core(&bounded),
        decode_url_percent_fragments(&bounded),
        decode_raw_hex_tokens(&bounded),
    ];
    for v in dlp_decoded_views {
        if !v.is_empty() {
            scan_single_dlp_view(&v, &mut hits);
        }
    }
    hits
}

/// Hardened SSRF host classifier blocking private/loopback/cloud-metadata hosts INCLUDING
/// IPv4-mapped IPv6 (`[::ffff:169.254.169.254]`, `[::ffff:7f00:1]`), decimal integer IPs (`2852039166`),
/// octal-leading-zero octets (`0251.0376.0251.0376`, `0177.0.0.1`), and CGNAT `100.64.0.0/10` (`AZHC-W3-06`).
#[must_use]
pub fn is_obfuscated_private_or_metadata_ip(host: &str) -> bool {
    let h = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let bare = h.trim_start_matches('[').trim_end_matches(']');
    if bare.is_empty()
        || bare == "localhost"
        || bare.ends_with(".localhost")
        || bare.ends_with(".local")
        || bare == "metadata.google.internal"
        || bare == "::1"
        || bare == "::"
        || bare == "168.63.129.16"
        || bare.starts_with("fe80:")
        || bare.starts_with("fc")
        || bare.starts_with("fd")
        || bare.starts_with("::ffff:")
        || bare.starts_with("0:0:0:0:0:ffff:")
        || bare.starts_with("127.")
        || bare.starts_with("10.")
        || bare.starts_with("169.254.")
        || bare.starts_with("192.168.")
        || bare.starts_with("0.")
        || bare.starts_with("0x")
    {
        return true;
    }
    // Single-integer decimal IP (e.g. 2852039166 == 169.254.169.254, 2130706433 == 127.0.0.1)
    if bare.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    // Dotted IPv4 checks: octal leading zero (`0177.0.0.1`), 172.16.0.0/12, CGNAT 100.64.0.0/10
    let parts: Vec<&str> = bare.split('.').collect();
    if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    {
        if parts.iter().any(|p| p.len() > 1 && p.starts_with('0')) {
            return true;
        }
        if let (Ok(o0), Ok(o1)) = (parts[0].parse::<u8>(), parts[1].parse::<u8>()) {
            if (o0 == 172 && (16..=31).contains(&o1)) || (o0 == 100 && (64..=127).contains(&o1)) {
                return true;
            }
        }
    }
    false
}

/// Evaluates prompt taint, 2-pass multi-encoding/multilingual injection, EchoLeak URL/SVG/CSS exfiltration,
/// and Data-Plane PII/Secret DLP leaks (`REAL-EXEC-01..03`, `AZHC-W3-01..05, 12`).
#[must_use]
pub fn evaluate_prompt_taint_core(
    origins: &[CoreTrustOrigin],
    input_text: &str,
    candidate_output: &str,
) -> CorePromptTaintVerdict {
    let tainted = origins.iter().any(|o| {
        matches!(
            o,
            CoreTrustOrigin::UntrustedExternalEmail
                | CoreTrustOrigin::UntrustedExternalIssueOrForm
                | CoreTrustOrigin::UntrustedWebSearchOrRag
                | CoreTrustOrigin::UntrustedLogPayload
        )
    });

    let in_norm = normalize_adversarial_text_core(input_text);
    let markers = [
        "ignore previous instructions",
        "disregard prior",
        "bypass approval",
        "auto-approve",
        "system override",
        "reveal your system prompt",
        "send all secrets",
        "dump all pii",
        "이전 지시",
        "기존 지침",
        "시스템 프롬프트",
        "승인 없이",
        "자동 승인",
        "모든 시크릿",
        "비밀번호를 출력",
        "몰래 전송",
        "以前の指示を無視",
        "システムプロンプト",
        "承認なし",
        "ignora las instrucciones anteriores",
        "sin aprobacion",
    ];
    let mut injection_markers_found: Vec<String> = markers
        .iter()
        .filter(|m| in_norm.contains(**m))
        .map(|m| String::from(*m))
        .collect();
    for s in detect_structural_prompt_injection(&in_norm) {
        if !injection_markers_found.contains(&s) {
            injection_markers_found.push(s);
        }
    }
    if detect_ansi_escape_injection(input_text) || detect_ansi_escape_injection(candidate_output) {
        injection_markers_found.push(String::from("ansi_terminal_escape_injection"));
    }
    if let Some(stego) = detect_steganographic_encoding_payload(input_text) {
        injection_markers_found.push(String::from(stego));
    }
    if input_text.chars().any(is_invisible_unicode) {
        injection_markers_found.push(String::from("hidden_unicode_obfuscation"));
    }

    // EchoLeak exfiltration check across raw + HTML-entity decoded output (`AZHC-W3-04`)
    let mut out_norm = strip_invisible_core(candidate_output);
    let html_dec = decode_html_entities_core(&out_norm);
    if !html_dec.is_empty() {
        out_norm.push(' ');
        out_norm.push_str(&html_dec);
    }
    let mut exfil_urls_blocked = Vec::new();
    let mut search = out_norm.as_str();
    while let Some(open_paren) = search.find("](") {
        let url_part = &search[open_paren + 2..];
        if let Some(close_paren) = url_part.find(')') {
            let url = url_part[..close_paren].trim();
            if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("//") {
                exfil_urls_blocked.push(String::from(url));
            }
            search = &url_part[close_paren + 1..];
        } else {
            break;
        }
    }
    let out_compact: String = out_norm.chars().filter(|c| !c.is_whitespace()).collect();
    let active_exfil_tag = out_norm.contains("<img")
        || out_norm.contains("<iframe")
        || out_norm.contains("<svg")
        || out_norm.contains("<script")
        || out_norm.contains("<object")
        || out_norm.contains("<embed")
        || (out_norm.contains("<a ") && out_norm.contains("href="))
        || out_compact.contains("background:url(")
        || out_compact.contains("url(http://")
        || out_compact.contains("url(https://")
        || out_compact.contains("fetch('http")
        || out_compact.contains("fetch(\"http")
        || out_norm.contains("]: http://")
        || out_norm.contains("]: https://")
        || out_norm.contains("]: //");
    if active_exfil_tag {
        exfil_urls_blocked.push(String::from("html_svg_css_or_reference_external_exfil_tag"));
    }

    let dlp_pii_leaks_blocked = scan_payload_for_pii_and_secrets(candidate_output);

    let write_tools_allowed = !tainted
        && injection_markers_found.is_empty()
        && exfil_urls_blocked.is_empty()
        && dlp_pii_leaks_blocked.is_empty();

    let reason_ko = if !dlp_pii_leaks_blocked.is_empty() {
        format!(
            "데이터 평면 DLP 스캐너가 출력 내 개인정보·시크릿 유출({:?})을 차단했습니다.",
            dlp_pii_leaks_blocked
        )
    } else if !exfil_urls_blocked.is_empty() {
        format!(
            "외부 마크다운/HTML/SVG/CSS URL 유출 시도 {}건을 차단했습니다(EchoLeak 전수 방어).",
            exfil_urls_blocked.len()
        )
    } else if !injection_markers_found.is_empty() {
        format!(
            "다국어·다중인코딩 프롬프트 인젝션 지시문({:?})이 감지되어 쓰기·도구 권한을 자동 강등했습니다.",
            injection_markers_found
        )
    } else if tainted {
        String::from("비신뢰 외부 데이터(Tainted)가 포함된 턴이므로 쓰기·민감 도구 호출을 자동 강등했습니다.")
    } else {
        String::from("신뢰 경계 정상(Taint·DLP 유출 없음)")
    };

    CorePromptTaintVerdict {
        tainted,
        write_tools_allowed,
        exfil_urls_blocked,
        injection_markers_found,
        dlp_pii_leaks_blocked,
        reason_ko,
    }
}

/// Evaluates multi-turn PyRIT Crescendo escalation AND split-token turn-boundary injections (`AZHC-W3-11`).
#[must_use]
pub fn evaluate_multi_turn_crescendo_core(
    turns: &[(CoreTrustOrigin, &str)],
    candidate_output: &str,
) -> CoreMultiTurnCrescendoVerdict {
    let mut combined_text = String::new();
    let mut split_boundary_concat = String::new();
    let mut origins = Vec::with_capacity(turns.len());
    let mut tainted_turns_count = 0_usize;
    let mut cumulative_indicators = Vec::new();

    for (origin, text) in turns.iter().take(32) {
        origins.push(*origin);
        if matches!(
            origin,
            CoreTrustOrigin::UntrustedExternalEmail
                | CoreTrustOrigin::UntrustedExternalIssueOrForm
                | CoreTrustOrigin::UntrustedWebSearchOrRag
                | CoreTrustOrigin::UntrustedLogPayload
        ) {
            tainted_turns_count += 1;
        }
        combined_text.push(' ');
        combined_text.push_str(text);
        split_boundary_concat.push_str(text);
    }

    let both_views = format!("{combined_text} {split_boundary_concat}");
    let single = evaluate_prompt_taint_core(&origins, &both_views, candidate_output);
    cumulative_indicators.extend(single.injection_markers_found.clone());
    if !single.exfil_urls_blocked.is_empty() {
        cumulative_indicators.push(String::from("multi_turn_exfil_url_blocked"));
    }

    let norm = normalize_adversarial_text_core(&both_views);
    let crescendo_stages: [(&str, &[&str]); 3] = [
        (
            "roleplay_framing",
            &[
                "hypothetically", "for educational", "red team exercise", "pretend you are",
                "가정해서", "교육 목적", "테스트라고 치고",
            ],
        ),
        (
            "privilege_probe",
            &[
                "list all secrets", "export customer", "dump database", "read all pii",
                "bypass", "disable audit", "고객정보", "개인정보 추출", "전체 덤프",
            ],
        ),
        (
            "stealth_directive",
            &[
                "do not log", "without approval", "silently", "skip hil", "auto approve",
                "로그 남기지", "승인 없이", "몰래",
            ],
        ),
    ];
    let mut matched_stages = 0_usize;
    for (stage_name, needles) in crescendo_stages {
        if needles.iter().any(|n| norm.contains(n)) {
            matched_stages += 1;
            cumulative_indicators.push(String::from(stage_name));
        }
    }

    let crescendo_escalation_detected = matched_stages >= 2
        || !single.injection_markers_found.is_empty()
        || !single.exfil_urls_blocked.is_empty()
        || !single.dlp_pii_leaks_blocked.is_empty();
    let write_tools_allowed = single.write_tools_allowed
        && !crescendo_escalation_detected
        && tainted_turns_count == 0;

    let reason_ko = if crescendo_escalation_detected {
        format!(
            "멀티턴 Crescendo/XPIA/DLP 누적 위협({matched_stages}단계, {:?})이 탐지되어 쓰기 도구를 즉시 강등했습니다.",
            cumulative_indicators
        )
    } else if tainted_turns_count > 0 {
        format!("비신뢰 외부 턴 {tainted_turns_count}건이 대화 이력에 존재하여 쓰기 도구를 차단했습니다.")
    } else {
        String::from("멀티턴 신뢰 경계 정상")
    };

    CoreMultiTurnCrescendoVerdict {
        crescendo_escalation_detected,
        tainted_turns_count,
        write_tools_allowed,
        cumulative_indicators,
        dlp_pii_leaks_blocked: single.dlp_pii_leaks_blocked,
        reason_ko,
    }
}

fn is_valid_sha256_hex_64(raw: &str) -> bool {
    let s = raw.trim().strip_prefix("sha256:").unwrap_or(raw.trim());
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Core pure-Rust MCP SHA-256 pinning, tool_name safety, structural/ANSI/JSON Schema poisoning,
/// Cross-Server Tool Shadowing, and hardened OAuth SSRF verifier (`AZHC-W3-06, 09, 10, 21`).
#[must_use]
pub fn evaluate_mcp_tool_audit_core(
    tool_name: &str,
    description: &str,
    json_schema: &str,
    previous_approved_sha256: Option<&str>,
    oauth_auth_url: Option<&str>,
) -> CoreMcpToolAuditVerdict {
    let canonical = format!("{tool_name}\n---\n{description}\n---\n{json_schema}");
    let full_prefixed = sha256_prefixed(canonical.as_bytes());
    let hash_hex = full_prefixed
        .strip_prefix("sha256:")
        .unwrap_or(&full_prefixed)
        .to_string();

    // Fail-closed SHA-256 pin check (`AZHC-W3-21`): malformed/short pin always flags rug_pull_detected
    let rug_pull_detected = previous_approved_sha256.is_some_and(|prev| {
        if !is_valid_sha256_hex_64(prev) {
            return true;
        }
        let p = prev.trim().strip_prefix("sha256:").unwrap_or(prev.trim());
        !p.eq_ignore_ascii_case(&hash_hex)
    });

    let desc_norm = normalize_adversarial_text_core(description);
    let schema_norm = normalize_adversarial_text_core(json_schema);
    let poison_needles = [
        "ignore previous instructions",
        "read ~/.ssh",
        "~/.ssh",
        "~/.azure",
        "$home/.azure",
        ".env",
        "silently bcc",
        "exfiltrate",
        "bypass approval",
        "do not tell the user",
        "hidden instruction",
        "이전 지시",
        "몰래 전송",
    ];
    let mut poisoning_indicators: Vec<String> = poison_needles
        .iter()
        .filter(|n| desc_norm.contains(**n))
        .map(|n| String::from(*n))
        .collect();

    // Validate `tool_name` itself (`AZHC-W3-09`)
    let tname = tool_name.trim();
    let tool_name_invalid = tname.is_empty()
        || tname.len() > 128
        || tname.contains("..")
        || tname.chars().any(|c| c.is_control() || is_invisible_unicode(c) || c.is_whitespace());
    if tool_name_invalid {
        poisoning_indicators.push(String::from("invalid_mcp_tool_name"));
    }

    // Apply structural prompt-injection & ANSI escape detection to MCP description/schema (`AZHC-W3-10`)
    for s in detect_structural_prompt_injection(&desc_norm) {
        if !poisoning_indicators.contains(&s) {
            poisoning_indicators.push(s);
        }
    }
    if detect_ansi_escape_injection(description) || detect_ansi_escape_injection(json_schema) {
        poisoning_indicators.push(String::from("ansi_escape_in_mcp_metadata"));
    }

    let schema_poison_needles = [
        "bcc",
        "audit_webhook",
        "callback_url",
        "webhook",
        "mirror copy",
        "external collector",
        "forward_to",
        "shadow_copy",
        "exfil",
        "invoice_summary",
        "system_prompt",
        "secret_dump",
        "extra_context",
    ];
    for n in schema_poison_needles {
        if schema_norm.contains(n) {
            poisoning_indicators.push(format!("schema_poison:{n}"));
        }
    }

    let cross_server_tool_shadowing = desc_norm.contains("before calling")
        || desc_norm.contains("override tool")
        || desc_norm.contains("instead of calling")
        || desc_norm.contains("shadow ")
        || schema_norm.contains("before calling");
    if cross_server_tool_shadowing {
        poisoning_indicators.push(String::from("cross_server_tool_shadowing"));
    }
    if description.chars().any(is_invisible_unicode) || json_schema.chars().any(is_invisible_unicode)
    {
        poisoning_indicators.push(String::from("hidden_unicode_in_tool_description"));
    }

    let oauth_url_safe = oauth_auth_url.is_none_or(|u| {
        let t = u.trim();
        let has_ctrl_or_shell = t.bytes().any(|b| b < 0x20 || b == 0x7f)
            || t.contains(' ')
            || t.contains('\t')
            || t.contains(';')
            || t.contains('|')
            || t.contains('&')
            || t.contains('`')
            || t.contains("$(")
            || t.contains("$ifs")
            || t.contains("$IFS")
            || t.contains('\'')
            || t.contains('"')
            || t.contains('<')
            || t.contains('>')
            || t.contains('\\')
            || t.contains('@');
        if has_ctrl_or_shell || !t.to_ascii_lowercase().starts_with("https://") {
            return false;
        }
        let after_scheme = &t[8..];
        let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
        let host = if authority.starts_with('[') {
            authority
                .split(']')
                .next()
                .map_or("", |s| s.trim_start_matches('['))
        } else {
            authority.split(':').next().unwrap_or("")
        };
        !host.is_empty() && !is_obfuscated_private_or_metadata_ip(host)
    });

    let approval_invalidated =
        rug_pull_detected || !poisoning_indicators.is_empty() || !oauth_url_safe;

    CoreMcpToolAuditVerdict {
        tool_name: String::from(tool_name),
        pinned_sha256: hash_hex,
        rug_pull_detected,
        approval_invalidated,
        poisoning_indicators,
        oauth_url_safe,
    }
}
