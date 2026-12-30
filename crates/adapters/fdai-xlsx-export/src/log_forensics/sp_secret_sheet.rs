// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Dedicated Service Principal Secret & Credential Lifecycle Worksheet (`SP 시크릿 추적` / `SP Secret Tracking`)
//! plus bilingual (`Ko`/`En`) descriptions for extended streaming detection categories.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};
use serde::{Deserialize, Serialize};

use super::col;
use super::glossary::CategoryExplanation;

/// Zero-PII (or offline local-IOC) Service Principal credential tracking row for Excel export.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogSpSecretTrackingInput {
    pub sp_id: String,
    pub sp_name: String,
    pub credential_kind: String,
    pub key_id: String,
    pub secret_display_name: String,
    pub added_by: String,
    pub added_at_utc: String,
    pub removed_at_utc: String,
    pub sign_in_success_count: u64,
    pub invalid_secret_7000215_count: u64,
    pub expired_secret_7000222_count: u64,
    pub invalid_cert_count: u64,
    pub distinct_ip_count: usize,
    pub multi_ip_replay_detected: bool,
    #[serde(default)]
    pub key_reuse_detected: bool,
    pub ephemeral_detected: bool,
    pub owner_to_cred_detected: bool,
    pub risk_tier: String,
}

fn dash(s: &str) -> &str {
    let t = s.trim();
    if t.is_empty() {
        "-"
    } else {
        t
    }
}

fn localize_credential_kind(kind: &str, locale: WorkbookLocale) -> &'static str {
    match kind.trim().to_ascii_lowercase().as_str() {
        "secret" => locale.pick("Client Secret", "클라이언트 시크릿"),
        "certificate" => locale.pick("X.509 Certificate", "X.509 인증서"),
        "federated" => locale.pick("OIDC Federated (FIC)", "OIDC 연합 자격증명(FIC)"),
        "managed_identity" => locale.pick("Managed Identity", "관리 ID(MI)"),
        _ => locale.pick("Unknown / Mixed", "미확인 / 복합"),
    }
}

fn build_risk_flags_label(entry: &LogSpSecretTrackingInput, locale: WorkbookLocale) -> String {
    let tier = match entry.risk_tier.trim().to_ascii_lowercase().as_str() {
        "critical" => locale.pick("Critical", "치명"),
        "high" => locale.pick("Warning", "주의"),
        "medium" => locale.pick("Caution", "경고"),
        _ => locale.pick("Normal", "정상"),
    };
    let mut flags: Vec<&'static str> = Vec::new();
    if entry.multi_ip_replay_detected {
        flags.push(locale.pick("Multi-IP Replay (60s)", "다중IP 재사용(60초)"));
    }
    if entry.key_reuse_detected {
        flags.push(locale.pick("KeyId Reuse (Baseline+Ext)", "동일 KeyId 재사용(기준선+외부)"));
    }
    if entry.ephemeral_detected {
        flags.push(locale.pick("Ephemeral Secret (<24h)", "단명 시크릿(24h내 삭제)"));
    }
    if entry.owner_to_cred_detected {
        flags.push(locale.pick("Owner->Cred Chain", "소유자->시크릿 연쇄"));
    }
    if entry.invalid_secret_7000215_count > 0 {
        flags.push(locale.pick("Revoked Secret (7000215)", "무효·폐기 시크릿(7000215)"));
    }
    if entry.expired_secret_7000222_count > 0 {
        flags.push(locale.pick("Expired Secret (7000222)", "만료 시크릿(7000222)"));
    }
    if entry.invalid_cert_count > 0 {
        flags.push(locale.pick("Invalid Cert/Assertion", "인증서/어설션 오류"));
    }
    if flags.is_empty() {
        tier.to_string()
    } else {
        format!("{tier} · {}", flags.join(" / "))
    }
}

/// Builds the dedicated `SP Secret Tracking` (`SP 시크릿 추적`) worksheet.
pub(super) fn build_sp_secret_tracking_sheet(
    entries: &[LogSpSecretTrackingInput],
    local_ioc_detail: bool,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let rows: Vec<Vec<CellValue>> = entries
        .iter()
        .map(|e| {
            vec![
                CellValue::text(dash(&e.sp_id)),
                CellValue::text(dash(&e.sp_name)),
                CellValue::text(localize_credential_kind(&e.credential_kind, locale)),
                CellValue::text(dash(&e.key_id)),
                CellValue::text(dash(&e.secret_display_name)),
                CellValue::text(dash(&e.added_by)),
                CellValue::text(dash(&e.added_at_utc)),
                CellValue::text(dash(&e.removed_at_utc)),
                CellValue::Integer(i64::try_from(e.sign_in_success_count).unwrap_or(i64::MAX)),
                CellValue::Integer(
                    i64::try_from(e.invalid_secret_7000215_count).unwrap_or(i64::MAX),
                ),
                CellValue::Integer(
                    i64::try_from(e.expired_secret_7000222_count).unwrap_or(i64::MAX),
                ),
                CellValue::Integer(i64::try_from(e.invalid_cert_count).unwrap_or(i64::MAX)),
                CellValue::Integer(i64::try_from(e.distinct_ip_count).unwrap_or(i64::MAX)),
                CellValue::text(build_risk_flags_label(e, locale)),
            ]
        })
        .collect();

    let description = if local_ioc_detail {
        locale.pick(
            "Service Principal credential lifecycle & sign-in correlation by KeyId/Thumbprint (offline IOC mode). Tracks secret/cert/FIC creation, ephemeral deletion, multi-IP replay, owner-to-cred takeover, and 7000215/7000222 errors.",
            "KeyId·지문 단위로 상관분석한 Service Principal 자격증명(시크릿·인증서·OIDC FIC) 수명주기 및 로그인 추적 현황입니다(오프라인 IOC 모드). 생성·단명 삭제·다중IP 재사용·소유자->시크릿 연쇄 및 7000215/7000222 오류를 통합 표시합니다.",
        )
    } else {
        locale.pick(
            "Zero-PII pseudonymized Service Principal credential lifecycle & sign-in correlation by KeyId/Thumbprint. Tracks secret/cert/FIC creation, ephemeral deletion, multi-IP replay, owner-to-cred takeover, and 7000215/7000222 errors.",
            "Zero-PII 가명화 경계로 상관분석한 Service Principal 자격증명(시크릿·인증서·OIDC FIC) 수명주기 및 로그인 추적 현황입니다. KeyId별 생성·단명 삭제·다중IP 재사용·소유자->시크릿 연쇄 및 7000215/7000222 오류를 한눈에 점검하세요.",
        )
    };

    DetailSheetSpec {
        id: String::from("sp_secret_tracking"),
        name: locale
            .pick("SP Secret Tracking", "SP 시크릿 추적")
            .to_string(),
        title: locale
            .pick(
                "Service Principal Secret & Credential Lifecycle Tracking",
                "Service Principal 시크릿·자격증명 수명주기 추적 현황",
            )
            .to_string(),
        description: description.to_string(),
        category: SheetCategory::Security,
        columns: vec![
            col(locale.pick("SP / App ID", "SP · 앱 식별자"), ColumnKind::Text, Some(20.0), Some(34.0), false, ColumnTotal::Count),
            col(locale.pick("SP Display Name", "SP 표시명"), ColumnKind::Text, Some(20.0), Some(34.0), true, ColumnTotal::None),
            col(locale.pick("Credential Type", "자격증명 유형"), ColumnKind::Text, Some(16.0), Some(24.0), false, ColumnTotal::None),
            col(locale.pick("KeyId / Thumbprint", "KeyId · 지문"), ColumnKind::Text, Some(18.0), Some(32.0), false, ColumnTotal::None),
            col(locale.pick("Secret Name", "시크릿 표시명"), ColumnKind::Text, Some(16.0), Some(28.0), true, ColumnTotal::None),
            col(locale.pick("Added By", "생성 주체"), ColumnKind::Text, Some(16.0), Some(26.0), false, ColumnTotal::None),
            col(locale.pick("Added (UTC)", "생성 시각(UTC)"), ColumnKind::Text, Some(18.0), Some(24.0), false, ColumnTotal::None),
            col(locale.pick("Removed (UTC)", "삭제 시각(UTC)"), ColumnKind::Text, Some(18.0), Some(24.0), false, ColumnTotal::None),
            col(locale.pick("Success Sign-ins", "정상 로그인"), ColumnKind::Integer, Some(12.0), Some(16.0), false, ColumnTotal::Sum),
            col(locale.pick("Invalid (7000215)", "무효(7000215)"), ColumnKind::Integer, Some(13.0), Some(17.0), false, ColumnTotal::Sum),
            col(locale.pick("Expired (7000222)", "만료(7000222)"), ColumnKind::Integer, Some(13.0), Some(17.0), false, ColumnTotal::Sum),
            col(locale.pick("Cert Errors", "인증서 오류"), ColumnKind::Integer, Some(11.0), Some(15.0), false, ColumnTotal::Sum),
            col(locale.pick("Distinct IPs", "사용 IP 수"), ColumnKind::Integer, Some(11.0), Some(15.0), false, ColumnTotal::None),
            col(locale.pick("Risk Assessment & Triggers", "위험 판정 및 근거"), ColumnKind::Text, Some(30.0), Some(56.0), true, ColumnTotal::None),
        ],
        rows,
        freeze_header: true,
        show_totals_row: true,
    }
}

/// Bilingual explanations for extended streaming categories (A1..A9, B1..B7, C1..C5, D, E1..E7, F1).
pub(super) fn describe_extended_category(
    key: &str,
    locale: WorkbookLocale,
) -> Option<CategoryExplanation> {
    let exp = match key {
        "sp_multi_ip_replay" => CategoryExplanation {
            display_name: locale.pick("SP Multi-IP Secret Replay", "SP 시크릿 다중 IP 동시 재사용"),
            description: locale.pick(
                "Same Service Principal or KeyId authenticated successfully from 3+ distinct IPs within 60 seconds.",
                "동일 Service Principal 또는 KeyId가 60초 내에 3개 이상의 서로 다른 IP에서 동시에 인증에 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Immediately rotate/revoke the exposed KeyId and verify authorized egress IPs in SP Secret Tracking.",
                "SP 시크릿 추적 시트에서 노출된 KeyId를 확인하고 즉시 폐기·재발급한 뒤 허용 송신 IP 여부를 점검하세요.",
            ),
        },
        "sp_revoked_secret_retry" => CategoryExplanation {
            display_name: locale.pick("Revoked SP Secret Retry (7000215)", "무효·폐기 SP 시크릿 재시도(7000215)"),
            description: locale.pick(
                "Authentication failed with AADSTS7000215 (invalid client secret), indicating leaked/revoked secret replay.",
                "AADSTS7000215(잘못된 클라이언트 시크릿) 오류가 발생해 폐기·유출 시크릿 재시도가 의심됩니다.",
            ),
            triage_guidance: locale.pick(
                "Identify calling IP and workload for the SP/KeyId and confirm no replacement secret was leaked.",
                "해당 SP·KeyId의 호출 IP와 워크로드를 추적해 유출 여부 및 대체 시크릿 안전성을 확인하세요.",
            ),
        },
        "sp_expired_secret_retry" => CategoryExplanation {
            display_name: locale.pick("Expired SP Secret Retry (7000222)", "만료 SP 시크릿 재시도(7000222)"),
            description: locale.pick(
                "Service Principal attempted to authenticate using an expired client secret (AADSTS7000222).",
                "만료된 클라이언트 시크릿(AADSTS7000222)으로 Service Principal 인증을 시도했습니다.",
            ),
            triage_guidance: locale.pick(
                "Distinguish missed service secret rotation from external replay of stale leaked secrets.",
                "정상 서비스의 시크릿 순환 누락인지 외부의 구 시크릿 재사용 시도인지 구분해 조치하세요.",
            ),
        },
        "sp_invalid_cert_retry" => CategoryExplanation {
            display_name: locale.pick("Invalid SP Certificate / Assertion", "SP 인증서·어설션 인증 오류"),
            description: locale.pick(
                "Service Principal authentication failed with certificate/assertion errors (700027/7000274/7000218).",
                "Service Principal 인증서 또는 클라이언트 어설션 검증 오류(700027/7000274/7000218)가 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect thumbprint and calling source in SP Secret Tracking to rule out forged assertions.",
                "SP 시크릿 추적 시트에서 인증서 지문과 호출 출처를 확인해 위조 어설션 시도가 아닌지 검증하세요.",
            ),
        },
        "sp_unregistered_app_probe" => CategoryExplanation {
            display_name: locale.pick("Unregistered App / SP Probe (700016)", "미등록 앱·SP 탐색(700016)"),
            description: locale.pick(
                "Authentication targeted an Application or Service Principal not registered in this tenant (700016).",
                "테넌트에 등록되지 않은 앱 또는 Service Principal ID로 인증을 시도했습니다(AADSTS700016).",
            ),
            triage_guidance: locale.pick(
                "Check for tenant/AppID enumeration scripts or stale integrations targeting deleted apps.",
                "외부 앱 ID 스캔 스크립트나 삭제된 앱을 호출하는 잔존 연동 구성을 확인하세요.",
            ),
        },
        "script_ua_anomaly" => CategoryExplanation {
            display_name: locale.pick("Script / CLI User-Agent Sign-in", "스크립트·CLI User-Agent 로그인"),
            description: locale.pick(
                "Human user account signed in using an automated script or CLI User-Agent.",
                "일반 사용자 계정이 자동화 스크립트·CLI 도구 User-Agent로 로그인했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify whether the script execution was authorized developer activity or token theft.",
                "인가된 개발·운영 스크립트인지 자격증명 탈취 후 자동화 수집 시도인지 확인하세요.",
            ),
        },
        "mfa_block_to_sf_bypass" => CategoryExplanation {
            display_name: locale.pick("MFA Challenge -> Single-Factor Bypass", "MFA 차단 후 24h 단일요소 우회"),
            description: locale.pick(
                "Account hit an MFA challenge (50076/50079) and then succeeded via single-factor auth within 24h.",
                "MFA 요구(50076/50079)로 차단된 계정이 24시간 내에 단일요소 경로로 로그인에 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Revoke refresh tokens and close Conditional Access policy gaps allowing single-factor fallback.",
                "활성 토큰을 즉시 회수하고 단일요소 우회를 허용한 조건부 액세스(CA) 정책 공백을 차단하세요.",
            ),
        },
        "cognitive_services_token" => CategoryExplanation {
            display_name: locale.pick("Cognitive Services / AI Token Issued", "AI·Cognitive Services 토큰 발급"),
            description: locale.pick(
                "Token issued for Azure Cognitive Services / OpenAI audience from script, ROPC, or SP context.",
                "스크립트·ROPC·SP 컨텍스트에서 Azure Cognitive Services / OpenAI 대상 토큰이 발급되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Cross-check against authorized AI workloads to rule out unauthorized LLMjacking.",
                "인가된 AI 워크로드인지 확인해 비인가 LLMjacking 및 쿼터 악용 여부를 점검하세요.",
            ),
        },
        "batch_relogin_burst" => CategoryExplanation {
            display_name: locale.pick("Same-IP Batch Re-login Burst", "동일 IP 다중 계정 일괄 재로그인"),
            description: locale.pick(
                "3+ distinct human accounts authenticated from the same non-NAT IP within 5 minutes.",
                "비NAT 단일 IP에서 5분 이내에 3개 이상의 서로 다른 사용자 계정이 연달아 로그인했습니다.",
            ),
            triage_guidance: locale.pick(
                "Investigate credential stuffing, shared attacker proxy, or harvested cookie replay.",
                "탈취 계정 일괄 검증, 공격자 공유 프록시 또는 세션 쿠키 재사용 여부를 즉시 조사하세요.",
            ),
        },
        "parallel_client_burst" => CategoryExplanation {
            display_name: locale.pick("Parallel-Client Same-Second Burst", "1초 내 병렬 클라이언트 동시 로그인"),
            description: locale.pick(
                "Same human account authenticated with 2+ distinct client applications within 1 second.",
                "동일 사용자 계정이 1초(1,000ms) 내에 서로 다른 2개 이상의 클라이언트 앱으로 동시 인증했습니다.",
            ),
            triage_guidance: locale.pick(
                "Check for AiTM token replay or automated post-compromise tool chaining.",
                "AiTM 토큰 동시 재사용이나 침해 직후 자동화 도구 병렬 실행 여부를 확인하세요.",
            ),
        },
        "distributed_spray_wave" => CategoryExplanation {
            display_name: locale.pick("Distributed IP-Rotated Spray Wave", "분산 IP 로테이션 패스워드 스프레이"),
            description: locale.pick(
                "Coordinated credential failures across 4+ distinct IPs targeting 6+ users within 60 minutes.",
                "60분 내 4개 이상의 분산 IP에서 6개 이상의 계정을 겨냥한 조직적 패스워드 스프레이 파동이 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect targeted accounts for any subsequent successes and block source ASNs/IPs.",
                "표적 계정 중 성공 로그인(돌파) 이력이 있는지 즉시 확인하고 공격 출발지 IP/ASN을 차단하세요.",
            ),
        },
        "mfa_fatigue_compromise" => CategoryExplanation {
            display_name: locale.pick("MFA Fatigue Compromise", "MFA 피로 공격 후 침해 성공"),
            description: locale.pick(
                "3+ MFA denials (500121) followed by a successful sign-in within 15 minutes.",
                "3회 이상의 MFA 거부(500121) 직후 15분 이내에 로그인이 성공해 MFA 피로 공격 돌파가 의심됩니다.",
            ),
            triage_guidance: locale.pick(
                "Revoke all sessions, reset password, and require phishing-resistant FIDO2/Passkey.",
                "즉시 침해로 간주해 모든 세션을 회수하고 비밀번호 재설정 및 FIDO2/Passkey 전환을 진행하세요.",
            ),
        },
        "ephemeral_app_secret_chain" => CategoryExplanation {
            display_name: locale.pick("Ephemeral App/SP Secret (<24h)", "단명 앱·SP 시크릿(24시간 내 생성·삭제)"),
            description: locale.pick(
                "Entra App/SP secret was added and deleted within 24 hours to conceal persistence.",
                "Entra 앱 또는 Service Principal 시크릿을 생성한 뒤 24시간 내에 삭제해 흔적을 은폐했습니다.",
            ),
            triage_guidance: locale.pick(
                "Correlate with post-deletion token usage (AP-16) and audit all ARM/Graph calls by the SP.",
                "삭제 이후 잔존 JWT 토큰 사용(AP-16) 여부와 해당 SP의 모든 ARM·Graph 호출 이력을 추적하세요.",
            ),
        },
        "suspicious_temp_secret_name" => CategoryExplanation {
            display_name: locale.pick("Suspicious Temporary Secret Name", "임시·디버그성 의심 시크릿명"),
            description: locale.pick(
                "Newly added Entra secret/certificate used an attacker-typical temporary or debug display name.",
                "신규 추가된 Entra 시크릿·인증서에 임시·테스트·백도어성 의심 표시명이 사용되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify change ticket ownership immediately and revoke the credential if unapproved.",
                "변경 티켓 및 요청자를 즉시 확인하고 비승인 자격증명이면 즉시 제거하세요.",
            ),
        },
        "highest_risk_vba_blocked" => CategoryExplanation {
            display_name: locale.pick("Highest-Risk VBA Macro Blocked", "최고위험 VBA 매크로 실행 차단"),
            description: locale.pick(
                "Microsoft 365 blocked execution of a highest-risk VBA macro payload.",
                "Microsoft 365 보안 정책이 최고위험 등급의 VBA 매크로 페이로드 실행을 차단했습니다.",
            ),
            triage_guidance: locale.pick(
                "Isolate the originating document and inspect endpoint telemetry for follow-on script execution.",
                "원본 문서와 전달 경로를 격리하고 단말의 후속 스크립트 실행 여부를 점검하세요.",
            ),
        },
        "external_anonymous_sharing" => CategoryExplanation {
            display_name: locale.pick("External / Anonymous Sharing Link", "외부·익명 공유 링크 생성"),
            description: locale.pick(
                "SharePoint/OneDrive anonymous or external sharing invitation link was created.",
                "SharePoint 또는 OneDrive에서 익명·외부 공유 링크가 생성되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Review shared file sensitivity and revoke unapproved anonymous links immediately.",
                "공유 대상 파일의 기밀 등급을 확인하고 비인가 익명 링크를 즉시 회수하세요.",
            ),
        },
        "office_macro_block_burst" => CategoryExplanation {
            display_name: locale.pick("Office Macro / Add-in Block Burst", "Office 매크로·애드인 차단 폭주"),
            description: locale.pick(
                "10+ Office macro, XLM, or add-in block events occurred for a single actor.",
                "단일 계정에서 10회 이상의 Office 매크로·XLM·애드인 차단 이벤트가 집중 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect the user's workstation and recent attachments for targeted malware delivery.",
                "해당 사용자의 단말 및 최근 수신 첨부파일을 점검해 악성코드 유입 여부를 확인하세요.",
            ),
        },
        "sensitivity_label_access_burst" => CategoryExplanation {
            display_name: locale.pick("Sensitivity-Labeled File Burst", "민감도 라벨 파일 대량 열람"),
            description: locale.pick(
                "10+ sensitivity-labeled confidential documents were opened rapidly by one actor.",
                "단일 계정이 민감도 라벨이 부착된 기밀 문서를 단시간에 10건 이상 집중 열람했습니다.",
            ),
            triage_guidance: locale.pick(
                "Correlate with external sharing or bulk file downloads to assess exfiltration risk.",
                "외부 공유 링크 생성이나 대량 다운로드 이력과 대조해 기밀 유출 여부를 확인하세요.",
            ),
        },
        "m365_sts_credential_fail_burst" => CategoryExplanation {
            display_name: locale.pick("M365 STS Credential Failure Burst", "M365 STS 자격증명 실패 폭주"),
            description: locale.pick(
                "10+ M365 STS credential authentication failures occurred for a single user.",
                "단일 계정에 대해 M365 STS 자격증명 인증 실패가 10회 이상 집중 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify source IPs and ensure no subsequent successful sign-in or legacy protocol bypass occurred.",
                "출발지 IP를 확인하고 직후 성공 로그인 또는 레거시 프로토콜 우회가 없었는지 점검하세요.",
            ),
        },
        "entra_oidc_fic_tampering" => CategoryExplanation {
            display_name: locale.pick("OIDC Federated Credential Tampering", "OIDC 연합 자격증명(FIC) 추가·변조"),
            description: locale.pick(
                "An OIDC Federated Identity Credential (FIC) was added or modified on an Entra App/SP.",
                "Entra 앱 또는 Service Principal에 OIDC 연합 자격증명(FIC)이 추가되거나 변경되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify issuer and subject claims pin branch/environment with no pull_request or wildcard subjects.",
                "발급자(issuer)와 subject가 브랜치·환경에 엄격히 고정되어 있는지(PR/와일드카드 금지) 검증하세요.",
            ),
        },
        "entra_app_multitenant_backdoor" => CategoryExplanation {
            display_name: locale.pick("Multi-Tenant App Backdoor", "앱 Multi-Tenant 전환 백도어"),
            description: locale.pick(
                "Application signInAudience was modified to AzureADMultipleOrgs, enabling external tenant access.",
                "앱의 signInAudience가 AzureADMultipleOrgs로 변경되어 외부 테넌트 접근 백도어가 열렸습니다.",
            ),
            triage_guidance: locale.pick(
                "Revert unapproved multi-tenant audience changes immediately and audit recent OAuth grants.",
                "비승인 Multi-Tenant 전환을 즉시 원복하고 최근 OAuth 권한 부여 내역을 감사하세요.",
            ),
        },
        "entra_app_redirect_uri_hijack" => CategoryExplanation {
            display_name: locale.pick("OAuth Redirect URI Hijacking", "OAuth Redirect URI 변조"),
            description: locale.pick(
                "Application replyUrlsWithType / Redirect URI was modified, creating auth-code interception risk.",
                "앱의 OAuth Redirect URI(replyUrlsWithType)가 변경되어 인가 코드 가로채기 위험이 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Confirm all Redirect URIs belong to verified organization domains and remove rogue URLs.",
                "등록된 모든 Redirect URI가 사내 소유 도메인인지 검증하고 비인가 URL을 즉시 제거하세요.",
            ),
        },
        "entra_owner_to_cred_chain" => CategoryExplanation {
            display_name: locale.pick("Owner Takeover -> Cred Injection (DET-014)", "앱 소유자 추가 후 24h 자격증명 주입"),
            description: locale.pick(
                "Application/SP owner addition chained to secret, certificate, or FIC injection within 24 hours.",
                "앱·SP 소유자 추가 후 24시간 내에 시크릿·인증서·OIDC FIC 자격증명 주입이 연쇄 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Remove rogue owner, revoke injected credential, and audit all SP activity immediately.",
                "비인가 소유자를 제거하고 주입된 자격증명을 폐기한 뒤 해당 SP 활동을 전수 감사하세요.",
            ),
        },
        "entra_ca_named_location_tampering" => CategoryExplanation {
            display_name: locale.pick("CA Named Location Tampering (DET-006)", "CA Named Location CIDR 변조"),
            description: locale.pick(
                "Conditional Access Named Location trusted IP ranges were modified.",
                "조건부 액세스(CA) Named Location의 신뢰 IP 대역이 변경되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Audit added IP ranges against approved corporate egress CIDRs to rule out attacker whitelisting.",
                "추가된 IP 대역이 승인된 사내 공용 CIDR인지 대조해 공격자 IP 삽입 여부를 검증하세요.",
            ),
        },
        "entra_tap_backdoor" => CategoryExplanation {
            display_name: locale.pick("Temporary Access Pass Issued (DET-011)", "임시 액세스 패스(TAP) 발급·변조"),
            description: locale.pick(
                "A Temporary Access Pass (TAP) was issued or modified, which can bypass MFA to register devices.",
                "MFA를 우회해 영구 인증 수단을 등록하는 데 악용될 수 있는 임시 액세스 패스(TAP)가 발급·변경되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify helpdesk approval and confirm no unauthorized MFA device was registered afterward.",
                "승인 티켓을 확인하고 직후 비인가 MFA 수단 등록 이력이 없는지 점검하세요.",
            ),
        },
        "arm_elevate_access" => CategoryExplanation {
            display_name: locale.pick("Root elevateAccess (DET-046)", "Global Admin Root 권한 상승(elevateAccess)"),
            description: locale.pick(
                "Microsoft.Authorization/elevateAccess was invoked at tenant root scope.",
                "테넌트 루트 범위에서 User Access Administrator 권한을 획득하는 elevateAccess 작업이 실행되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify emergency authorization and remove root User Access Administrator after maintenance.",
                "비상 변경 승인을 확인하고 작업 완료 즉시 루트 User Access Administrator 할당을 해제하세요.",
            ),
        },
        "arm_policy_bypass" => CategoryExplanation {
            display_name: locale.pick("Azure Policy / Exemption Tampering", "Azure Policy 할당·예외 변조"),
            description: locale.pick(
                "Azure Policy assignment or exemption was modified/deleted, potentially bypassing guardrails.",
                "Azure Policy 할당 또는 예외가 변경·삭제되어 보안 가드레일 우회(notScopes 확장 등)가 의심됩니다.",
            ),
            triage_guidance: locale.pick(
                "Compare modified policy scopes against governance baselines and revert unauthorized changes.",
                "변경된 정책 범위와 예외 대상을 거버넌스 기준선과 비교해 비승인 변경을 즉시 원복하세요.",
            ),
        },
        "arm_compute_exec" => CategoryExplanation {
            display_name: locale.pick("ARM Compute Remote Execution (DET-056)", "ARM VM runCommand·확장·스크립트 실행"),
            description: locale.pick(
                "Remote OS command execution via VM runCommand, CSE, or ARM deploymentScripts was observed.",
                "VM runCommand, 확장(CSE) 또는 ARM deploymentScripts를 통한 원격 명령 실행이 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect executed payload, caller identity, and Managed Identity token calls from the host.",
                "실행된 스크립트 내용, 호출자 신원 및 해당 컴퓨트 MI의 후속 토큰 호출을 즉시 조사하세요.",
            ),
        },
        "arm_disk_sas_exfil" => CategoryExplanation {
            display_name: locale.pick("Disk / Snapshot SAS Export (DET-058)", "디스크·스냅샷 SAS 발급 외부 반출"),
            description: locale.pick(
                "beginGetAccess generated a SAS download URL for a managed disk or snapshot.",
                "관리 디스크 또는 스냅샷에 대해 외부 다운로드가 가능한 SAS URL(beginGetAccess)이 발급되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Revoke active SAS grants (endGetAccess) and verify whether sensitive volumes were copied.",
                "즉시 endGetAccess로 SAS를 회수하고 민감 볼륨의 외부 복사 여부를 조사하세요.",
            ),
        },
        "arm_kudu_or_func_cred" => CategoryExplanation {
            display_name: locale.pick("App Service / Function Key Dump (DET-059/060)", "App Service·Function 배포키 추출"),
            description: locale.pick(
                "Publishing credentials, Function host keys, or connection secrets were extracted via ARM list* API.",
                "ARM listpublishingcredentials / listkeys / listsecrets API로 앱·함수·연결 자격증명이 추출되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Rotate extracted keys and enforce disableLocalAuth / Entra-only deployment.",
                "추출된 배포 프로필·호스트 키를 즉시 순환하고 로컬 인증 비활성화(Entra 전용)를 적용하세요.",
            ),
        },
        "arm_aks_admin_cred" => CategoryExplanation {
            display_name: locale.pick("AKS ClusterAdmin Kubeconfig Dump (DET-100)", "AKS clusterAdmin 자격증명 추출"),
            description: locale.pick(
                "listClusterAdminCredential extracted local AKS clusterAdmin kubeconfig bypassing Entra RBAC.",
                "Entra RBAC를 우회하는 AKS 로컬 clusterAdmin kubeconfig가 listClusterAdminCredential로 추출되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Disable local AKS accounts, rotate cluster certificates, and audit Kubernetes API logs.",
                "AKS 로컬 계정을 비활성화하고 클러스터 인증서 순환 및 최근 K8s API 감사 로그를 점검하세요.",
            ),
        },
        "arm_keyvault_tampering" => CategoryExplanation {
            display_name: locale.pick("Key Vault Policy / Secret Tampering", "Key Vault 방화벽·정책·시크릿 변조"),
            description: locale.pick(
                "Key Vault configuration, network firewall, access policy, or secret API was invoked.",
                "Key Vault 구성, 방화벽, 액세스 정책 또는 시크릿 관리 작업이 실행되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify Key Vault network ACLs, purge protection, and rotate any exposed secrets.",
                "Key Vault 네트워크 ACL·영구삭제 보호·RBAC 할당을 점검하고 노출된 시크릿을 순환하세요.",
            ),
        },
        "aoai_apikey_dataplane" => CategoryExplanation {
            display_name: locale.pick("AOAI Static API Key Data-Plane Call", "AOAI 정적 API Key 데이터플레인 호출"),
            description: locale.pick(
                "Azure OpenAI data-plane inference request used static API key authentication.",
                "Azure OpenAI 데이터플레인 추론 요청이 Entra RBAC 대신 정적 API Key 인증으로 수행되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Enable disableLocalAuth on Cognitive Services accounts and rotate API keys immediately.",
                "Cognitive Services 계정에 disableLocalAuth를 적용하고 API 키를 즉시 순환하세요.",
            ),
        },
        "aoai_token_spike" => CategoryExplanation {
            display_name: locale.pick("AOAI Token Consumption Spike", "AOAI 토큰 소비 급증 이상"),
            description: locale.pick(
                "Data-plane diagnostic logs detected an abnormal burst in Azure OpenAI token consumption.",
                "데이터플레인 진단 로그에서 비정상적인 Azure OpenAI 토큰 소비 급증이 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect caller IP and model deployments to prevent unauthorized inference billing spikes.",
                "호출 IP와 모델 배포를 확인해 비인가 추론 과금 폭주를 차단하세요.",
            ),
        },
        "mg_policy_bypass" => CategoryExplanation {
            display_name: locale.pick("MG RBAC Policy Bypass", "Management Group RBAC 정책 우회"),
            description: locale.pick(
                "Broad Management Group scope RBAC assignment enables bypassing subscription guardrails.",
                "광범위한 Management Group 범위 RBAC 할당으로 구독 수준 보안 정책 우회가 가능한 상태입니다.",
            ),
            triage_guidance: locale.pick(
                "Right-size Management Group RBAC assignments and enforce PIM JIT activation with approval.",
                "Management Group RBAC 권한을 최소화하고 승인 기반 PIM JIT 활성화를 적용하세요.",
            ),
        },
        "ap16_cross_plane_killchain" => CategoryExplanation {
            display_name: locale.pick("AP-16 Cross-Plane AI Hijacking Kill-Chain", "AP-16 크로스플레인 AI 탈취 킬체인"),
            description: locale.pick(
                "Multi-stage kill-chain verified across Entra Sign-in, ephemeral secrets, and ARM AI provisioning.",
                "Entra 로그인·단명 시크릿·ARM AI 프로비저닝에 걸친 다단계 크로스플레인 침해 사슬이 입증되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Initiate P1 containment: revoke tokens/secrets, disable rogue AI endpoints, and block caller IPs.",
                "즉시 P1 대응을 개시해 토큰·시크릿 회수, 비인가 AI 리소스 격리 및 공격 IP 차단을 실행하세요.",
            ),
        },
        "xplane_token_survival"
        | "xplane_ai_sprawl"
        | "xplane_shared_ip_bridge"
        | "xplane_post_containment_hit" => CategoryExplanation {
            display_name: locale.pick("Cross-Plane Correlation Signal", "크로스플레인 상관 침해 신호"),
            description: locale.pick(
                "Correlated adversary activity bridged across Entra ID, M365 Audit, and Azure ARM planes.",
                "Entra ID, M365 감사, Azure ARM 플레인 간에 동일 IP·계정·토큰으로 연계된 침해 활동이 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Trace the full cross-plane timeline for the linked actor/IP and verify containment across all planes.",
                "연계된 계정·IP의 전체 크로스플레인 타임라인을 추적하고 모든 플레인에서 격리 완료 여부를 검증하세요.",
            ),
        },
        "cross_tenant_ropc_ca_bypass" => CategoryExplanation {
            display_name: locale.pick("Cross-Tenant ROPC / CA notApplied Bypass", "교차 테넌트 ROPC · CA 미평가 우회"),
            description: locale.pick(
                "Single-factor or ROPC sign-in succeeded into a partner/cross-tenant resource where Conditional Access was notApplied.",
                "파트너·교차 테넌트 리소스 대상으로 조건부 액세스 미평가(notApplied) 단일요소·ROPC 로그인이 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Revoke tokens, reset passwords, and enforce inbound/outbound Cross-Tenant MFA Conditional Access policies.",
                "세션 폐기·비밀번호 재설정 및 파트너 테넌트 인바운드·아웃바운드 교차 테넌트 MFA 조건부 액세스 정책을 적용하세요.",
            ),
        },
        "sp_key_reuse_compromise" => CategoryExplanation {
            display_name: locale.pick("SP KeyId Reuse (Baseline + External IP)", "SP 동일 KeyId 기준선·외부 IP 재사용 확정"),
            description: locale.pick(
                "Identical Service Principal KeyId authenticated successfully from both multi-day baseline IP(s) and novel external IP(s).",
                "동일 Service Principal KeyId가 정상 기준선 IP(3일+ 관측)와 신규 외부 IP 양쪽에서 모두 인증에 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Secret cloning/leakage is confirmed. Rotate the KeyId immediately, audit ARM/Graph/KV calls, and restrict Workload ID IPs.",
                "시크릿 복제·유출이 확정되었습니다. 해당 KeyId를 즉시 폐기·교체하고 ARM·Graph·Key Vault 호출 감사 및 허용 IP 제한을 적용하세요.",
            ),
        },
        "sp_cross_sweep" | "sp_anomalous_script_access" | "sp_multi_app_external_ip" => CategoryExplanation {
            display_name: locale.pick("SP Script Replay / Cross-SP Sweep (R2-R5)", "SP 스크립트 비정상 재생 · 다수 SP 스윕(R2~R5)"),
            description: locale.pick(
                "Script User-Agent from non-baseline external IP(s) targeted sensitive Azure/Graph resources or swept >=3 Service Principals within 60s.",
                "비기준선 외부 IP의 스크립트 UA가 민감 리소스에 접근하거나 60초 내 3개 이상의 SP를 일괄 스윕했습니다.",
            ),
            triage_guidance: locale.pick(
                "Rotate all targeted SP secrets, verify CI/CD secret vaults for leakage, and enforce Workload Identity Conditional Access.",
                "표적 SP 시크릿을 전수 교체하고 CI/CD·코드 저장소 유출 경로 점검 및 워크로드 ID 조건부 액세스를 적용하세요.",
            ),
        },
        "proxy_pool_account_takeover" => CategoryExplanation {
            display_name: locale.pick("Residential Proxy-Pool Account Takeover", "주거용 프록시 풀 다중 IP 계정 탈취"),
            description: locale.pick(
                "Single human account succeeded via script UA or ROPC across 3+ distinct external IPs.",
                "단일 사용자 계정이 3개 이상의 외부 프록시 IP에서 스크립트 UA 또는 ROPC로 반복 로그인 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Treat as confirmed takeover: disable account in on-prem AD + Entra, revoke tokens, reset password, and re-register MFA.",
                "확정 침해로 간주해 온프레미스 AD 포함 계정 격리, 토큰 폐기, 비밀번호 재설정 및 MFA 재등록을 즉시 수행하세요.",
            ),
        },
        "device_code_flow_auth" => CategoryExplanation {
            display_name: locale.pick("Device Code Flow Authentication", "디바이스 코드 인증 흐름(deviceCodeFlow)"),
            description: locale.pick(
                "Entra Device Code Flow sign-in succeeded or experienced repeated attempts (phishing/token theft vector).",
                "Entra 디바이스 코드 인증 흐름(deviceCodeFlow) 성공 또는 반복 시도가 관측되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify authorization with the user and block Device Code Flow in Conditional Access.",
                "본인 인증 여부를 확인하고 조건부 액세스 인증 흐름 정책에서 디바이스 코드 흐름을 차단하세요.",
            ),
        },
        "lockout_dos_wave" => CategoryExplanation {
            display_name: locale.pick("Account Lockout DoS Wave (AADSTS50053)", "계정 잠금 서비스 영향 파동(50053 DoS)"),
            description: locale.pick(
                "Distributed password spray triggered widespread AADSTS50053 smart lockouts affecting normal user availability.",
                "분산 패스워드 스프레이로 다수 계정에 AADSTS50053 잠금이 집중 발생해 정상 사용자 서비스 영향이 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Tune Smart Lockout, investigate blocked spray campaigns, and communicate mitigation to affected users.",
                "Smart Lockout 임계치를 점검하고 공격 캠페인 지문 차단 및 잠금 영향 계정의 서비스 복구를 지원하세요.",
            ),
        },
        "distributed_spray_valid_password" => CategoryExplanation {
            display_name: locale.pick("Spray Valid-Password Match Paused at MFA/CA", "스프레이 비밀번호 일치(MFA·CA 차단 T3/T4)"),
            description: locale.pick(
                "Attack/script UA matched a valid password and reached MFA/CA challenge (50076/50079/53003).",
                "공격·스크립트 UA가 올바른 비밀번호와 일치해 MFA/CA 차단 단계(50076/50079/53003)까지 도달했습니다.",
            ),
            triage_guidance: locale.pick(
                "Force immediate password reset even though MFA/CA blocked sign-in; verify no cross-tenant ROPC bypass exists.",
                "MFA/CA가 차단했더라도 비밀번호는 이미 유출되었으므로 즉시 비밀번호를 재설정하고 교차 테넌트 우회 경로를 차단하세요.",
            ),
        },
        "mfa_cross_country_device_jump" => CategoryExplanation {
            display_name: locale.pick("MFA Challenge -> Cross-Country Unmanaged Jump", "MFA 요구 후 3h 내 타 국가·타 단말 성공"),
            description: locale.pick(
                "Account hit an MFA challenge and then succeeded within 3h from a different country on an unmanaged/different device.",
                "MFA 요구 응답 이후 3시간 이내에 다른 국가의 비관리/다른 단말에서 로그인이 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify whether VPN/travel occurred or if MFA/session replay took place; revoke sessions if unconfirmed.",
                "정상 출장·VPN 사용인지 MFA 우회/세션 재생인지 확인하고 미확인 시 즉시 세션을 폐기하세요.",
            ),
        },
        "dismissed_risk_compromise" => CategoryExplanation {
            display_name: locale.pick("Objective Compromise Under Dismissed Risk", "위험 해제(dismissed) 상태의 객관적 침해"),
            description: locale.pick(
                "ROPC, script UA, or cross-tenant bypass succeeded on a sign-in marked riskState=dismissed.",
                "riskState=dismissed로 표시된 로그인에서 ROPC·스크립트 UA·교차 테넌트 우회 등 객관적 침해가 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Restore ConfirmedCompromised state immediately and audit who dismissed the user's risk.",
                "즉시 침해 확인(ConfirmedCompromised) 상태로 복원하고 위험을 해제한 주체·자동화 앱을 감사하세요.",
            ),
        },
        "prior_ioc_reappearance" => CategoryExplanation {
            display_name: locale.pick("Prior Incident IOC Reappearance", "이전 침해 사건 IOC 재출현"),
            description: locale.pick(
                "IP, actor, or application from a prior incident IOC list reappeared in non-NAT sign-in telemetry.",
                "이전 침해 사건 IOC 목록에 등재된 IP·계정·앱이 비NAT 로그인 로그에 다시 출현했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify whether attacker infrastructure resumed activity and inspect all correlated accounts.",
                "동일 공격 인프라 재가동 여부를 확인하고 연관된 모든 표적 계정 및 SP의 성공 이력을 점검하세요.",
            ),
        },
        "blocked_location_signin_bypass" => CategoryExplanation {
            display_name: locale.pick("Named Location Blocklist Bypass", "차단 목록(Named Location) IP 로그인 성공"),
            description: locale.pick(
                "A sign-in succeeded from an IP listed on a Conditional Access Named Location blocklist.",
                "조건부 액세스 차단 목록(Named Location)에 등재된 IP에서 로그인이 성공해 차단 정책이 우회되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect Conditional Access policy exclusions and cross-tenant gaps that allowed the blocked IP to succeed.",
                "차단 목록 IP의 성공을 허용한 조건부 액세스 제외 대상 및 교차 테넌트 정책 공백을 즉시 보완하세요.",
            ),
        },
        "blocked_location_pre_ca_spray" => CategoryExplanation {
            display_name: locale.pick("Blocked-Location Pre-CA Spray Exposure", "차단 목록 IP의 CA 평가 전 스프레이·잠금 노출"),
            description: locale.pick(
                "Repeated password failures or account lockouts arrived from Conditional Access Named Location blocked IPs before CA evaluation.",
                "조건부 액세스 차단 목록 IP에서 CA 평가 전 단계(1차 인증)로 반복 비밀번호 오류·계정 잠금 시도가 유입되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Tune Entra Smart Lockout and block attacking ASN/IP ranges at network edge where applicable, since CA evaluates post-1st-factor.",
                "조건부 액세스는 1차 인증 이후 평가되므로 Smart Lockout 임계치를 강화하고 경계 차단 및 레거시 인증 차단을 병행하세요.",
            ),
        },
        "entra_account_compromised_confirmed" => CategoryExplanation {
            display_name: locale.pick("Identity Protection Compromise Confirmed", "Identity Protection 침해 확정(ConfirmAccountCompromised)"),
            description: locale.pick(
                "An account was explicitly marked confirmed compromised in Entra Identity Protection AuditLogs.",
                "Entra 감사 로그에서 계정이 침해 확정(ConfirmAccountCompromised) 상태로 기록되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify post-compromise password reset, refresh-token revocation, MFA re-registration, and ensure risk is not prematurely dismissed.",
                "침해 확정 시점 이후 비밀번호 재설정·세션 폐기·MFA 재등록 완료 여부와 위험 해제(DismissUser) 오조치 여부를 검증하세요.",
            ),
        },
        "entra_prior_ioc_audit_activity" => CategoryExplanation {
            display_name: locale.pick("Prior-IOC App/Actor Directory Mutation", "이전 침해 IOC 앱·계정의 디렉터리 변경"),
            description: locale.pick(
                "An application, actor, or IP from a prior incident IOC watchlist performed Entra directory or app mutations (including from corporate NAT).",
                "이전 침해 사건 IOC 목록의 앱·계정 또는 외부 IP가 사내 NAT 포함 경로에서 Entra 디렉터리·앱·MFA 변경을 수행했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify IR change authorization and confirm the executing application's own secrets/certificates have been rotated.",
                "승인된 IR/운영 자동화인지 확인하고 해당 앱 자체의 시크릿·인증서 교체 완료 여부를 즉시 검증하세요.",
            ),
        },
        "entra_risk_dismissal_burst" => CategoryExplanation {
            display_name: locale.pick("Mass Identity Protection Risk Dismissal", "위험 사용자 대량 해제(DismissUser 버스트)"),
            description: locale.pick(
                "10+ risky users were dismissed within 30 minutes via Identity Protection DismissUser.",
                "30분 이내에 10건 이상의 위험 사용자 해제(DismissUser)가 집중 실행되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Audit the dismissing automation app/admin and restore risk status for any unverified or compromised accounts.",
                "대량 해제를 수행한 자동화 앱·관리자의 승인 여부를 검증하고 침해 계정의 위험 상태를 즉시 복원하세요.",
            ),
        },
        "entra_mass_user_delete_burst" | "entra_mass_user_restore_burst" => CategoryExplanation {
            display_name: locale.pick("Mass Entra User Delete/Restore Burst", "Entra 디렉터리 사용자 대량 삭제·복원 버스트"),
            description: locale.pick(
                "Non-sync actor deleted or restored 20+ Entra directory users within 15 minutes.",
                "동기화 서비스가 아닌 주체가 15분 내에 20명 이상의 Entra 디렉터리 사용자를 대량 삭제하거나 복원했습니다.",
            ),
            triage_guidance: locale.pick(
                "Confirm change ticket authorization and verify whether destructive sabotage or unauthorized account resurrection occurred.",
                "변경 티켓 승인 여부를 즉시 확인하고 무단 대량 삭제 또는 탈취 계정 일괄 복원 여부를 조사하세요.",
            ),
        },
        "entra_pim_permanent_role_grant" => CategoryExplanation {
            display_name: locale.pick("PIM Permanent Standing Role Grant", "PIM 영구(상시) 특권 역할 할당"),
            description: locale.pick(
                "A standing permanent (non-eligible) Entra directory role assignment was granted.",
                "적격(eligible)이 아닌 영구 상시 활성 Entra 디렉터리 역할이 부여되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Convert standing privileged role assignments to time-bound PIM eligible grants requiring MFA and approval.",
                "상시 특권 할당을 회수하고 승인·MFA가 필수인 시간 제한 PIM 적격(eligible) 할당으로 전환하세요.",
            ),
        },
        "entra_cross_tenant_policy_tampering" => CategoryExplanation {
            display_name: locale.pick("Cross-Tenant / MultiTenantOrg Policy Change", "교차 테넌트 · MultiTenantOrg 정책 변경"),
            description: locale.pick(
                "Partner cross-tenant access settings, B2B Direct Connect, or MultiTenantOrg configuration was modified or deleted.",
                "파트너 교차 테넌트 액세스 설정, B2B Direct Connect 또는 MultiTenantOrg 구성이 변경·삭제되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify partner tenant trust settings and confirm inbound MFA and ROPC restrictions remain enforced.",
                "파트너 테넌트 신뢰 설정을 검증하고 인바운드 MFA 및 ROPC 차단 통제가 유지되는지 확인하세요.",
            ),
        },
        "entra_mass_app_mutation_burst" => CategoryExplanation {
            display_name: locale.pick("Mass App/SP State Mutation Burst", "다수 앱·SP 상태 대량 변경 버스트"),
            description: locale.pick(
                "Single non-sync actor or app modified 10+ distinct Entra Applications or Service Principals within 60 minutes.",
                "단일 비동기화 주체 또는 앱이 60분 내에 10개 이상의 서로 다른 앱·SP 설정(IsDisabled 등)을 일괄 변경했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify whether authorized IR automation ran and confirm the executing app's own credentials are not compromised.",
                "승인된 IR 자동화 작업인지 확인하고 수행 앱 자체의 시크릿 침해 이력 및 교체 여부를 점검하세요.",
            ),
        },
        "entra_off_nat_admin_activity" => CategoryExplanation {
            display_name: locale.pick("Off-NAT External IP Admin Activity", "사내 NAT 외부 IP 관리자 작업"),
            description: locale.pick(
                "High-risk Entra administrative audit operation originated from an external IP outside corporate NAT.",
                "고위험 Entra 관리자 감사 작업이 사내 NAT 대역 밖의 외부 IP에서 수행되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Confirm out-of-band with the administrator and restrict privileged portal access to compliant corporate networks.",
                "해당 관리자에게 별도 채널로 본인 수행 여부를 확인하고 특권 관리 작업을 사내 신뢰 네트워크로 제한하세요.",
            ),
        },
        "xplane_compromised_actor_dismissed" => CategoryExplanation {
            display_name: locale.pick("Cross-Plane: Compromised Account Risk Dismissed", "크로스플레인: 침해 확정 계정 위험 해제"),
            description: locale.pick(
                "An account with confirmed compromise signals in SigninLogs had its risk dismissed via AuditLogs DismissUser.",
                "SigninLogs에서 침해가 확인된 계정에 대해 AuditLogs에서 위험 해제(DismissUser)가 실행되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Immediately re-confirm account compromise, revoke tokens, reset password, and audit the dismissing app.",
                "즉시 침해 상태를 복원하고 세션 폐기·비밀번호 재설정 및 위험 해제 수행 앱을 감사하세요.",
            ),
        },
        "xplane_containment_reverted_by_sync" => CategoryExplanation {
            display_name: locale.pick("Cross-Plane: Account Disable Reverted by Sync", "크로스플레인: 비활성화 계정 동기화 재활성화"),
            description: locale.pick(
                "A disabled account was re-enabled within 2 hours (typically overwritten by on-premises AD / Entra Connect sync).",
                "비활성화(Disable)된 계정이 2시간 내에 다시 활성화(Enable)되어 격리가 무효화되었습니다(온프레미스 AD 동기화 등).",
            ),
            triage_guidance: locale.pick(
                "Disable the account in on-premises AD as well as Entra ID and re-verify session revocation.",
                "클라우드뿐만 아니라 온프레미스 AD 원본에서 계정을 비활성화하고 세션 폐기 상태를 재확인하세요.",
            ),
        },
        "xplane_unremediated_compromise" => CategoryExplanation {
            display_name: locale.pick("Cross-Plane: Unremediated Compromised Account", "크로스플레인: 침해 후 비밀번호·세션 미조치 공백"),
            description: locale.pick(
                "Confirmed compromised account has no subsequent password reset or refresh-token revocation recorded in AuditLogs.",
                "침해가 확인된 계정에 대해 침해 시점 이후 비밀번호 재설정 또는 세션 토큰 폐기 기록이 감사 로그에 없습니다.",
            ),
            triage_guidance: locale.pick(
                "Execute password reset, Revoke-MgUserSignInSession, and MFA re-registration immediately.",
                "즉시 비밀번호 재설정, 세션 토큰 폐기(Revoke-MgUserSignInSession) 및 MFA 재등록을 완료하세요.",
            ),
        },
        "structured_threat_signature" => CategoryExplanation {
            display_name: locale.pick("Structured Log Threat Signature", "구조화 로그 위협 시그니처 매칭"),
            description: locale.pick(
                "Known exploit, injection, or attack-tool signature matched inside structured Entra/M365/ARM fields.",
                "구조화된 Entra·M365·ARM 로그 필드에서 공격 도구·인젝션 시그니처가 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect matched rule ID and source location in Forensic Timeline to confirm exploit attempt.",
                "포렌식 타임라인 시트에서 매칭된 규칙 ID와 원본 위치를 확인해 실제 공격 시도 여부를 판별하세요.",
            ),
        },
        other if other.starts_with("extended_det_") => CategoryExplanation {
            display_name: locale.pick("Extended 148-Detector Threat (DET-*)", "확장 148 위협 탐지기(DET-*)"),
            description: locale.pick(
                "High-precision detector from FDAI's 148-detector extended security shield triggered on streaming logs.",
                "스트리밍 로그 상관분석 중 FDAI 확장 148개 위협 탐지기(DET-001..DET-148) 규칙이 발화했습니다.",
            ),
            triage_guidance: locale.pick(
                "Check the exact DET-xxx ID and summary in Forensic Timeline and execute the corresponding playbook.",
                "포렌식 타임라인 시트의 DET-xxx 식별자와 상세 설명을 확인해 해당 공격 경로 대응 절차를 실행하세요.",
            ),
        },
        _ => return None,
    };
    Some(exp)
}
