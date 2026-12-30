// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP helper for Microsoft 365 / Purview Unified Audit Log (UAL) attachment summarization &
//! bilingual grounded Markdown rendering (the file is not stored, the result holds no PII).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_domain_core::subscription_security_shield::m365_audit_detector::{
    M365AuditDetectionReport, M365AuditDetectionSummary,
};
use serde_json::Value;

use super::chat_attachment_analyzer::{AttachmentDetectedKind, ChatAttachmentAnalysis};

pub(super) fn is_m365_audit_json_record(row: &Value) -> bool {
    row.get("auditData").is_some()
        || row.get("AuditData").is_some()
        || (row.get("Workload").is_some() && row.get("Operation").is_some())
        || (row.get("서비스").is_some() && row.get("작업").is_some())
}

pub(super) fn summarize_m365_audit_report(
    filename: String,
    format: String,
    column_names: Vec<String>,
    report: M365AuditDetectionReport,
    elapsed_ms: u64,
) -> ChatAttachmentAnalysis {
    let mut cats: BTreeMap<String, usize> = BTreeMap::new();
    let mut max_score = 0_u32;
    for sig in &report.signals {
        max_score = max_score.max(sig.anomaly_score_x100);
        let bucket = if sig.signal_id.starts_with("ual-entra-cred") {
            "entra_app_secret_persistence"
        } else if sig.signal_id.starts_with("ual-oauth") {
            "oauth_consent_and_grants"
        } else if sig.signal_id.starts_with("ual-role-esc") {
            "privileged_role_escalation"
        } else if sig.signal_id.starts_with("ual-bec-rule") {
            "exchange_bec_inbox_rule"
        } else if sig.signal_id.starts_with("ual-mail-harvest") {
            "exchange_mass_mail_harvest"
        } else if sig.signal_id.starts_with("ual-file-exfil") {
            "sharepoint_bulk_file_download"
        } else if sig.signal_id.starts_with("ual-mass-delete") {
            "bulk_or_hard_delete"
        } else if sig.signal_id.starts_with("ual-share") {
            "external_sharing_exposure"
        } else if sig.signal_id.starts_with("ual-vba") || sig.signal_id.starts_with("ual-macro") {
            "office_macro_addin_block"
        } else if sig.signal_id.starts_with("ual-dlp") {
            "purview_dlp_match"
        } else if sig.signal_id.starts_with("ual-sensitivity") {
            "sensitivity_label_burst"
        } else if sig.signal_id.starts_with("ual-cred-fail")
            || sig.signal_id.starts_with("ual-ip-spray")
        {
            "sts_credential_attack"
        } else {
            "other_m365_audit_anomaly"
        };
        *cats.entry(String::from(bucket)).or_insert(0) += 1;
    }
    let records_evaluated = report.summary.records_evaluated;
    let signals_emitted = report.signals.len();
    ChatAttachmentAnalysis {
        filename,
        format,
        detected_kind: AttachmentDetectedKind::M365UnifiedAuditLog,
        records_evaluated,
        column_names: column_names.into_iter().take(32).collect(),
        elapsed_ms,
        entra_summary: None,
        m365_summary: Some(report.summary),
        arm_summary: None,
        cli_summary: None,
        easm_summary: None,
        entra_category_counts: cats,
        entra_signals_emitted: signals_emitted,
        entra_max_score_x100: max_score,
        general_summary: None,
        document: None,
    }
}

pub(super) fn render_m365_audit_markdown(
    analysis: &ChatAttachmentAnalysis,
    s: &M365AuditDetectionSummary,
    english: bool,
) -> String {
    let mut md = String::new();
    let critical_total = s.entra_persistence_events
        + s.role_escalation_events
        + s.inbox_or_forwarding_rule_events
        + s.highest_risk_vba_events
        + s.dlp_rule_match_events
        + s.mass_mail_harvest_users
        + s.mass_file_download_users;
    if english {
        md.push_str(&format!(
            "### In-Memory Microsoft 365 Unified Audit Log Analysis (`{}`)\n\n",
            analysis.filename
        ));
        md.push_str(&format!(
            "- **Privacy boundary**: The file is not stored. Only the result is kept, encrypted, for two minutes at most, without raw customer identifiers\n- **Dataset**: `{}` rows across `{}` M365 workloads (`{}` format, analyzed in `{} ms`)\n- **Overall verdict**: {} ({} prioritized security signals emitted, max score `{}`)\n\n",
            s.records_evaluated,
            s.distinct_workloads,
            analysis.format.to_ascii_uppercase(),
            analysis.elapsed_ms,
            if critical_total > 0 {
                "**CRITICAL identity persistence / exfiltration indicators detected — immediate triage recommended**"
            } else if analysis.entra_signals_emitted > 0 {
                "**Suspicious M365 audit activity detected — review recommended**"
            } else {
                "**No high-confidence attack pattern detected in this batch**"
            },
            analysis.entra_signals_emitted,
            analysis.entra_max_score_x100
        ));
        md.push_str("| Detection Dimension | Observed Count | Interpretation |\n|---|---:|---|\n");
        md.push_str(&format!("| Entra app cert/secret persistence (`Certificates & secrets` / credentials) | {} | Backdoor credential addition risk (T1098.001) |\n", s.entra_persistence_events));
        md.push_str(&format!("| OAuth app consent / delegated & app role grants / SPN creation | {} | Illicit OAuth consent / privilege expansion |\n", s.oauth_consent_and_grant_events));
        md.push_str(&format!("| Privileged role / domain escalations | {} | Directory or Exchange admin escalation |\n", s.role_escalation_events));
        md.push_str(&format!("| Exchange BEC InboxRule / TransportRule / forwarding rules | {} | Mailbox hiding or external auto-forwarding |\n", s.inbox_or_forwarding_rule_events));
        md.push_str(&format!("| Mass `MailItemsAccessed` harvest users (total items accessed) | {} ({}) | Potential BEC mailbox exfiltration (T1114.002) |\n", s.mass_mail_harvest_users, s.total_mail_items_accessed));
        md.push_str(&format!("| Bulk `FileDownloaded` users (total files downloaded) | {} ({}) | SharePoint/OneDrive data exfiltration |\n", s.mass_file_download_users, s.total_files_downloaded));
        md.push_str(&format!("| Mass deletion users (`HardDelete` events) | {} ({}) | Data destruction / evidence wiping |\n", s.mass_delete_users, s.hard_delete_events));
        md.push_str(&format!("| External sharing & inheritance break events | {} | Anonymous/company link or permission exposure |\n", s.external_sharing_events));
        md.push_str(&format!("| Office macro / add-in blocks (`HighestRiskVBABlocked`) | {} ({}) | Blocked XLM/VBA/HKCU add-in execution attempts |\n", s.macro_or_addin_blocked_events, s.highest_risk_vba_events));
        md.push_str(&format!("| Purview DLP rule matches (`SensitivityLabeledFileOpened`) | {} ({}) | Sensitive data policy alerts |\n", s.dlp_rule_match_events, s.sensitivity_label_open_events));
        md.push_str(&format!("| Entra STS credential failures (MFA/consent noise suppressed) | {} ({}) | Genuine password/lockout failures separated from MFA interrupts |\n\n", s.login_failed_credential_events, s.login_failed_noise_suppressed));
        md.push_str(
            "**Recommended next actions (Read-Only Advisory · HIL required for mutations):**\n",
        );
        md.push_str("1. Audit newly added Entra **Application Certificates/Secrets**, **OAuth Consents**, and **App Role Grants** for unauthorized persistence.\n");
        md.push_str("2. Inspect accounts flagged for **Mass `MailItemsAccessed`** and **Bulk `FileDownloaded`** for session token theft or BEC compromise.\n");
        md.push_str("3. Review **Purview DLP matches**, **HighestRiskVBABlocked**, and **HardDelete** bursts with endpoint Defender XDR telemetry.\n");
    } else {
        md.push_str(&format!(
            "### 첨부 Microsoft 365 통합 감사 로그(UAL) 인메모리 분석 결과 (`{}`)\n\n",
            analysis.filename
        ));
        md.push_str(&format!(
            "- **보안·프라이버시 경계**: **원본 파일은 저장하지 않습니다.** 분석 결과만 암호화해 최대 2분 보관하며, 원시 고객 식별자는 넣지 않습니다\n- **분석 규모**: 총 **{}행** · **{}개 M365 워크로드** (`{}` 포맷 · 소요 **{} ms**)\n- **종합 판정**: {} (우선순위 보안 시그널 **{}건** 도출 · 최고 위험 점수 `{}`)\n\n",
            s.records_evaluated,
            s.distinct_workloads,
            analysis.format.to_ascii_uppercase(),
            analysis.elapsed_ms,
            if critical_total > 0 {
                "**긴급(Critical) 영속성·유출 징후 탐지 — 즉시 조사 필요**"
            } else if analysis.entra_signals_emitted > 0 {
                "**의심 M365 감사 활동 탐지 — 우선 검토 권장**"
            } else {
                "**고신뢰 공격 패턴 미탐지 (정상 범위)**"
            },
            analysis.entra_signals_emitted,
            analysis.entra_max_score_x100
        ));
        md.push_str("| 탐지 항목 | 실측 건수 | 해석 |\n|---|---:|---|\n");
        md.push_str(&format!("| Entra 앱 인증서·시크릿 영속성 변경 (`Certificates & secrets`) | **{}** | 백도어 자격증명 추가 위험 (T1098.001) |\n", s.entra_persistence_events));
        md.push_str(&format!("| OAuth 앱 동의 · 위임 권한 부여 · SPN 생성 | **{}** | 불법 OAuth 동의 및 권한 확장 점검 |\n", s.oauth_consent_and_grant_events));
        md.push_str(&format!(
            "| 특권 역할·도메인 권한 상승 | **{}** | 디렉터리/Exchange 관리자 권한 변경 |\n",
            s.role_escalation_events
        ));
        md.push_str(&format!("| Exchange BEC 받은편지함·전달·위임 규칙 | **{}** | 메일 은폐 또는 외부 자동 전달 영속성 |\n", s.inbox_or_forwarding_rule_events));
        md.push_str(&format!("| 대량 메일 열람 (`MailItemsAccessed`) 의심 계정 (총 열람 메일) | **{}** ({}) | BEC 메일함 일괄 탈취 지표 (T1114.002) |\n", s.mass_mail_harvest_users, s.total_mail_items_accessed));
        md.push_str(&format!("| 대량 파일 다운로드 (`FileDownloaded`) 계정 (총 다운로드) | **{}** ({}) | SharePoint/OneDrive 대량 유출 의심 |\n", s.mass_file_download_users, s.total_files_downloaded));
        md.push_str(&format!("| 대량 삭제 계정 (영구 삭제 `HardDelete`) | **{}** ({}) | 데이터 파괴 또는 흔적 인멸 징후 |\n", s.mass_delete_users, s.hard_delete_events));
        md.push_str(&format!(
            "| 외부 공유 · 권한 상속 해제 이벤트 | {} | 익명/전사 공유 링크 및 권한 노출 |\n",
            s.external_sharing_events
        ));
        md.push_str(&format!("| Office 매크로·애드인 차단 (`HighestRiskVBABlocked`) | {} (**{}**) | XLM/VBA/HKCU 애드인 실행 차단 기록 |\n", s.macro_or_addin_blocked_events, s.highest_risk_vba_events));
        md.push_str(&format!("| Purview DLP 정책 매치 (민감 라벨 파일 열람) | **{}** ({}) | 민감 정보 유출 정책 위반 경보 |\n", s.dlp_rule_match_events, s.sensitivity_label_open_events));
        md.push_str(&format!("| Entra STS 자격증명 실패 (정상 MFA·동의 노이즈 억제) | {} ({}) | `InvalidUserNameOrPassword`/`IdsLocked`만 정밀 분리 |\n\n", s.login_failed_credential_events, s.login_failed_noise_suppressed));
        md.push_str("**권장 후속 조치 (조회 전용 권장 사항 · 실제 변경은 HIL 승인 필요):**\n");
        md.push_str("1. 변경된 **Entra 앱 인증서/시크릿**, **OAuth 동의**, **앱 역할 부여** 건이 승인된 변경 작업인지 즉시 대조하세요.\n");
        md.push_str("2. **대량 메일 열람(`MailItemsAccessed`)** 및 **대량 파일 다운로드(`FileDownloaded`)** 집중 계정의 세션 토큰·IP 이력을 확인하세요.\n");
        md.push_str("3. **Purview DLP 매치**, **`HighestRiskVBABlocked`**, **영구 삭제(`HardDelete`)** 발생 계정은 Defender XDR 단말 경보와 교차 검증하세요.\n");
    }
    md
}
