// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Bilingual (`Ko` / `En`) catalog of detection categories, plane metrics, scan overview fields,
//! daily anomaly hints, and the executive Glossary & Guide worksheet for `fdai-log` workbooks.

use std::collections::BTreeSet;

use fdai_contracts::xlsx_workbook::{
    CellValue, ColumnKind, ColumnTotal, DetailSheetSpec, SheetCategory, WorkbookLocale,
};

use super::{col, LogCliSummaryInput};

/// Human-readable display name, meaning, and triage guidance for a detection category.
#[derive(Clone, Copy, Debug)]
pub(super) struct CategoryExplanation {
    pub display_name: &'static str,
    pub description: &'static str,
    pub triage_guidance: &'static str,
}

/// Returns bilingual display name, explanation, and triage check guidance for any detection
/// category emitted by Entra ID Sign-in, Entra Directory Audit / M365 Unified Audit, Azure ARM,
/// Cross-Plane correlation, or Custom Log rules.
pub(super) fn describe_category(category: &str, locale: WorkbookLocale) -> CategoryExplanation {
    let key = category.trim().to_ascii_lowercase();
    match key.as_str() {
        // ── Entra ID Sign-in detections ──────────────────────────────────────────────
        "high_risk_compromise" => CategoryExplanation {
            display_name: locale.pick(
                "High-Risk Sign-in Succeeded",
                "고위험 로그인 성공 (침해 의심)",
            ),
            description: locale.pick(
                "A sign-in flagged as High Risk or Confirmed Compromised by Entra ID Protection completed successfully.",
                "Entra ID Protection이 고위험(High) 또는 침해 확정(Confirmed Compromised)으로 판정한 로그인이 실제로 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Revoke active refresh tokens immediately, verify MFA factors, and inspect subsequent directory/mail activity.",
                "활성 리프레시 토큰을 즉시 폐기하고 MFA 수단 변조 여부 및 이후 감사 로그를 확인하세요.",
            ),
        },
        "high_risk_signin" => CategoryExplanation {
            display_name: locale.pick("High-Risk Sign-in Attempt", "고위험 로그인 시도"),
            description: locale.pick(
                "Sign-in flagged with risk state/level (atRisk, medium/high risk, or anomalous token/IP indicators) that did not complete.",
                "위험 상태(atRisk) 또는 중·고위험 신호(익명 IP, 비정상 토큰 등)가 부여된 로그인 시도입니다(미성공/차단 포함).",
            ),
            triage_guidance: locale.pick(
                "Confirm whether Conditional Access blocked the attempt and correlate with same-actor successes.",
                "조건부 액세스(CA)로 정상 차단되었는지 확인하고 동일 행위자의 후속 성공 로그인을 대조하세요.",
            ),
        },
        "password_spray_compromise" => CategoryExplanation {
            display_name: locale.pick(
                "Password Spray Succeeded",
                "패스워드 스프레이 성공 (계정 탈취 의심)",
            ),
            description: locale.pick(
                "One source IP failed authentication across many distinct accounts and subsequently achieved a successful sign-in.",
                "단일 출발지 IP에서 다수 계정에 대해 반복 인증 실패 후 1개 이상 계정에서 실제 로그인 성공이 관측되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Treat the succeeded account as compromised: reset password, revoke sessions, and block the source IP.",
                "성공 계정을 침해 의심으로 간주하고 비밀번호 초기화·세션 폐기 및 출발지 IP 차단을 즉시 수행하세요.",
            ),
        },
        "password_spray" => CategoryExplanation {
            display_name: locale.pick("Password Spray Attempt", "패스워드 스프레이 공격 시도"),
            description: locale.pick(
                "One source IP generated credential failures across a wide fan-out of distinct tenant accounts (excluding dampened corporate NATs).",
                "단일 출발지 IP에서 다수의 서로 다른 계정에 광범위하게 비밀번호 대입 실패를 발생시켰습니다(사내 NAT 오탐 완화 적용).",
            ),
            triage_guidance: locale.pick(
                "Verify Entra Smart Lockout / IP block policies and confirm no sprayed account succeeded later.",
                "Entra Smart Lockout 및 IP 차단 정책을 점검하고 대상 계정 중 후속 성공 로그인 여부를 확인하세요.",
            ),
        },
        "post_denial_breakout" => CategoryExplanation {
            display_name: locale.pick(
                "Post-Denial Breakout Sign-in",
                "인증·MFA 차단 후 돌파 로그인",
            ),
            description: locale.pick(
                "An actor succeeded in signing in shortly after repeated credential failures, MFA denials, or Conditional Access blocks.",
                "반복된 인증 실패·MFA 거부·조건부 액세스 차단 직후 동일 행위자가 로그인에 성공한 패턴입니다.",
            ),
            triage_guidance: locale.pick(
                "Confirm whether the user legitimately retried or an attacker bypassed via legacy auth / MFA fatigue.",
                "사용자의 정상 재시도인지, 공격자의 레거시 인증·MFA 피로 우회 돌파인지 타임라인에서 앱·IP를 확인하세요.",
            ),
        },
        "impossible_travel" => CategoryExplanation {
            display_name: locale.pick("Impossible Travel", "불가능한 이동 (비정상 원거리 로그인)"),
            description: locale.pick(
                "Same account authenticated from geographically distant countries/coordinates faster than physically possible.",
                "동일 계정이 물리적으로 이동 불가능한 짧은 시간 안에 서로 다른 국가·원거리 좌표에서 로그인했습니다.",
            ),
            triage_guidance: locale.pick(
                "Rule out corporate VPN/SASE egress changes; otherwise revoke sessions and check token theft.",
                "사내 VPN·SASE 게이트웨이 전환 여부를 먼저 확인하고, 해당하지 않으면 토큰 탈취 가능성을 조사하세요.",
            ),
        },
        "mfa_fatigue" => CategoryExplanation {
            display_name: locale.pick("MFA Fatigue / Prompt Bombing", "MFA 피로 공격 (반복 승인 요청)"),
            description: locale.pick(
                "Repeated MFA prompt denials or timeouts concentrated on one account in a short window.",
                "짧은 시간 내 단일 계정에 MFA 승인 거부·타임아웃이 반복 발생해 사용자 오승인을 유도하는 패턴입니다.",
            ),
            triage_guidance: locale.pick(
                "Enforce number matching / phishing-resistant MFA (FIDO2/WHfB) and reset the user's password.",
                "비밀번호 유출 가능성이 높으므로 비밀번호를 즉시 변경하고 번호 일치·피싱 방지 MFA(FIDO2)를 적용하세요.",
            ),
        },
        "user_bruteforce" => CategoryExplanation {
            display_name: locale.pick("Single-Account Brute Force", "단일 계정 무차별 대입 시도"),
            description: locale.pick(
                "High volume of credential failures targeting a single account within the evaluation window.",
                "특정 단일 계정을 표적으로 단기간에 대량의 자격증명 실패가 집중 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect source IP/app (stale cached credentials vs external attacker) and verify lockout enforcement.",
                "만료된 비밀번호 캐시(동기화 앱)인지 외부 공격인지 앱·클라이언트 및 출발지 IP를 구분해 조치하세요.",
            ),
        },
        "ropc_bypass" => CategoryExplanation {
            display_name: locale.pick(
                "Legacy ROPC Auth (MFA Bypass Risk)",
                "레거시 ROPC 인증 (MFA 우회 위험)",
            ),
            description: locale.pick(
                "Authentication used Resource Owner Password Credentials (ROPC) or legacy non-interactive password flow that bypasses interactive MFA.",
                "대화형 MFA를 우회할 수 있는 ROPC(Resource Owner Password Credentials) 또는 레거시 비밀번호 흐름으로 로그인했습니다.",
            ),
            triage_guidance: locale.pick(
                "Migrate service/legacy apps to OAuth Authorization Code / Managed Identity and block legacy auth via CA.",
                "레거시 앱·스크립트를 OAuth/Managed Identity로 전환하고 조건부 액세스(CA)에서 레거시 인증을 차단하세요.",
            ),
        },
        "mfa_less_ai_app" => CategoryExplanation {
            display_name: locale.pick(
                "MFA-less AI / Cloud App Access",
                "MFA 미적용 AI·클라우드 앱 접근",
            ),
            description: locale.pick(
                "Successful sign-in to an AI, developer, or cloud management application without multi-factor authentication satisfied.",
                "AI·개발자·클라우드 관리 관련 앱에 다중 인증(MFA) 없이 단일 인증만으로 로그인에 성공했습니다.",
            ),
            triage_guidance: locale.pick(
                "Require MFA and compliant/managed devices for all AI, developer, and admin portals in Conditional Access.",
                "AI·개발·관리 포털 대상 조건부 액세스 정책에 MFA 및 규정 준수 디바이스 요구 조건을 적용하세요.",
            ),
        },
        "ca_block_burst" => CategoryExplanation {
            display_name: locale.pick(
                "Conditional Access Block Burst",
                "조건부 액세스(CA) 대량 차단",
            ),
            description: locale.pick(
                "An actor triggered a burst of Conditional Access policy blocks (e.g., unmanaged device, blocked location, or disallowed client).",
                "단일 행위자에게서 조건부 액세스(CA) 정책 차단(비관리 기기, 제한 국가, 비허용 클라이언트 등)이 집중 발생했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify if a misconfigured app/device is retrying in a loop or an attacker is probing CA policy gaps.",
                "비관리 기기·구버전 앱의 자동 재시도 루프인지, 공격자의 CA 정책 우회 탐색인지 앱·국가 정보를 확인하세요.",
            ),
        },
        "aitm_session_hijack" => CategoryExplanation {
            display_name: locale.pick("AiTM Session Hijack", "AiTM 중간자 세션 탈취 의심"),
            description: locale.pick(
                "Adversary-in-the-Middle phishing proxy or session cookie replay indicators across distinct network contexts.",
                "중간자(AiTM) 피싱 프록시 또는 서로 다른 네트워크 환경에서의 세션 토큰 재사용 징후가 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Revoke all refresh tokens, enforce token protection / FIDO2, and check inbox rules & MFA additions.",
                "모든 세션 토큰을 즉시 무효화하고 피싱 방지 MFA(FIDO2) 적용 및 사서함 규칙·MFA 추가 이력을 조사하세요.",
            ),
        },

        // ── Entra Directory Audit & M365 Unified Audit detections ────────────────────
        "entra_app_secret_persistence" => CategoryExplanation {
            display_name: locale.pick(
                "App Secret / Cert Persistence",
                "앱 시크릿·인증서 추가 (영속 백도어 의심)",
            ),
            description: locale.pick(
                "A client secret, key, or certificate credential was added to an Entra Application or Service Principal.",
                "Entra ID 애플리케이션 또는 서비스 주체(SP)에 새 클라이언트 시크릿·키·인증서가 추가되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify against approved change tickets; attackers add secrets to high-privilege apps for silent persistence.",
                "승인된 배포/키 회전 작업인지 대조하세요. 공격자가 고권한 앱에 비밀키를 심어 영속 접근을 확보하는 대표 수법입니다.",
            ),
        },
        "entra_ca_policy_tampering" => CategoryExplanation {
            display_name: locale.pick(
                "Conditional Access Policy Tampering",
                "조건부 액세스(CA) 정책 변조·삭제",
            ),
            description: locale.pick(
                "A Conditional Access policy or named trusted location was modified, disabled, or deleted in Entra Directory Audits.",
                "Entra 디렉터리 감사 로그에서 조건부 액세스(CA) 정책 또는 신뢰 위치 설정이 변경·비활성화·삭제되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Review exact modifiedProperties diff, confirm change authorization, and restore weakened CA controls immediately.",
                "변경 전후 속성(modifiedProperties)을 즉시 대조해 무단 예외 추가·비활성화 여부를 검증하고 원복하세요.",
            ),
        },
        "entra_mfa_method_tampering" => CategoryExplanation {
            display_name: locale.pick(
                "MFA / Auth Method Tampering",
                "MFA·인증 수단 무단 등록/변경",
            ),
            description: locale.pick(
                "A phone, authenticator app, FIDO2 key, or security info method was registered, changed, or reset for a user.",
                "계정의 전화번호·Authenticator 앱·FIDO2 키 등 보안 인증 수단이 새로 등록·변경·초기화되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Correlate with suspicious sign-ins for the same user; remove unverified MFA devices added after compromise.",
                "동일 사용자의 이상 로그인 시각과 대조해 공격자가 침해 직후 본인 MFA 기기를 등록했는지 반드시 확인하세요.",
            ),
        },
        "entra_federation_backdoor" => CategoryExplanation {
            display_name: locale.pick(
                "Domain Federation Backdoor",
                "도메인 페더레이션·신뢰 설정 변조",
            ),
            description: locale.pick(
                "Tenant domain federation settings, signing certificates, or identity provider trust parameters were altered.",
                "테넌트 도메인 페더레이션, 서명 인증서 또는 외부 IdP 신뢰 구성이 변경되었습니다(Golden SAML 위험).",
            ),
            triage_guidance: locale.pick(
                "Verify immediately with Global Admins; unauthorized federation changes allow forging tokens for any user.",
                "전역 관리자와 즉시 승인 여부를 확인하세요. 무단 변경 시 모든 계정 토큰 위조가 가능한 치명적 백도어입니다.",
            ),
        },
        "entra_app_owner_hijack" => CategoryExplanation {
            display_name: locale.pick(
                "App / SP Owner Addition",
                "앱·서비스 주체 소유자 무단 추가",
            ),
            description: locale.pick(
                "A new owner was added to an Entra Application or Service Principal, granting rights to add credentials.",
                "Entra 애플리케이션 또는 서비스 주체에 신규 소유자가 추가되었습니다(소유자는 앱 시크릿 추가 권한 보유).",
            ),
            triage_guidance: locale.pick(
                "Audit the target app's Graph/Azure permissions and verify the added owner is authorized.",
                "대상 앱이 보유한 Graph·Azure RBAC 권한을 확인하고 추가된 소유자가 정당한 담당자인지 검증하세요.",
            ),
        },
        "oauth_consent_and_grants" => CategoryExplanation {
            display_name: locale.pick(
                "OAuth App Consent / Permission Grant",
                "고권한 OAuth 앱 동의·권한 부여",
            ),
            description: locale.pick(
                "Admin/user OAuth consent, AppRoleAssignment, or delegated API permission grant was issued to an application.",
                "애플리케이션에 OAuth 동의, AppRoleAssignment 또는 위임/앱 API 권한이 새로 부여되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Check for Mail.Read, Files.Read.All, RoleManagement, or Directory.ReadWrite grants to unverified apps.",
                "비인가 앱에 메일·파일·디렉터리 쓰기 등 고위험 권한이 부여되지 않았는지 동의 내역을 감사하세요.",
            ),
        },
        "privileged_role_escalation" => CategoryExplanation {
            display_name: locale.pick(
                "Privileged Role Escalation",
                "전역·특권 관리자 역할 상승",
            ),
            description: locale.pick(
                "A principal was added to a high-privilege Entra directory role (e.g., Global Admin, Privileged Role Admin, Application Admin).",
                "계정 또는 서비스 주체가 전역 관리자·특권 역할 관리자 등 핵심 디렉터리 역할에 새로 할당되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Confirm PIM justification / approval ticket; revoke unauthorized permanent admin assignments immediately.",
                "PIM 활성화 승인 또는 변경 티켓과 대조하고 미승인 영구 특권 할당은 즉시 회수하세요.",
            ),
        },
        "exchange_bec_inbox_rule" | "suspicious_inbox_forwarding" => CategoryExplanation {
            display_name: locale.pick(
                "Suspicious Inbox / Forwarding Rule (BEC)",
                "사서함 자동 전달·숨김 규칙 (BEC 의심)",
            ),
            description: locale.pick(
                "Exchange mailbox inbox rule or forwarding configuration was created/modified to hide or exfiltrate emails.",
                "Exchange 사서함에 외부 자동 전달, 삭제/이동 숨김 등 비즈니스 이메일 침해(BEC) 의심 규칙이 생성·변경되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect the rule target/action, disable unauthorized rules, and audit the actor's recent sign-in sessions.",
                "규칙의 전달 대상·조건을 확인해 무단 규칙을 즉시 삭제하고 해당 계정의 로그인 세션을 점검하세요.",
            ),
        },
        "exchange_mass_mail_harvest" => CategoryExplanation {
            display_name: locale.pick("Mass Mail Harvesting", "대량 메일 수집·조회"),
            description: locale.pick(
                "Single actor performed unusually high-volume MailItemsAccessed / message read operations.",
                "단일 행위자가 단기간에 비정상적으로 많은 메일 항목을 대량 조회·수집했습니다.",
            ),
            triage_guidance: locale.pick(
                "Determine if an automated sync/eDiscovery job or compromised mailbox exfiltration occurred.",
                "정상 백업·eDiscovery 작업인지 침해 계정을 통한 대량 이메일 유출인지 클라이언트·IP를 확인하세요.",
            ),
        },
        "sharepoint_bulk_file_download" => CategoryExplanation {
            display_name: locale.pick(
                "SharePoint / OneDrive Bulk Download",
                "SharePoint·OneDrive 대량 파일 다운로드",
            ),
            description: locale.pick(
                "High-volume file downloads or sync reads from SharePoint/OneDrive by a single actor.",
                "단일 행위자가 SharePoint 또는 OneDrive에서 대량의 문서를 집중 다운로드했습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify business justification (e.g., departing user or compromised token) and check DLP alerts.",
                "퇴사자·비인가 외부 유출 또는 토큰 탈취 가능성을 점검하고 DLP 경보와 교차 확인하세요.",
            ),
        },
        "bulk_or_hard_delete" => CategoryExplanation {
            display_name: locale.pick("Bulk or Hard Deletion", "대량·영구 삭제 행위"),
            description: locale.pick(
                "Repeated permanent/hard delete operations across mail, files, or directory objects.",
                "메일·파일·디렉터리 개체에 대한 영구 삭제(HardDelete) 또는 대량 삭제가 반복 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Confirm retention/litigation hold status and check for evidence-tampering or destructive insider activity.",
                "보존 정책(Litigation Hold) 복구 가능 여부를 확인하고 증적 인멸·파괴 행위 여부를 조사하세요.",
            ),
        },
        "dlp_rule_match" => CategoryExplanation {
            display_name: locale.pick("DLP Policy Rule Match", "DLP 데이터 유출 방지 정책 탐지"),
            description: locale.pick(
                "Microsoft Purview Data Loss Prevention (DLP) rule triggered on sensitive data movement or sharing.",
                "민감 정보(개인정보·기밀문서 등)의 외부 공유·전송 시 DLP 정책 규칙에 매칭되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Inspect matched policy/severity and confirm whether sharing was blocked or overridden.",
                "매칭된 DLP 정책과 차단/허용 결과를 확인하고 민감 정보 외부 유출 여부를 점검하세요.",
            ),
        },
        "sts_credential_attack" => CategoryExplanation {
            display_name: locale.pick(
                "STS / Token Credential Attack",
                "STS·토큰 자격증명 공격",
            ),
            description: locale.pick(
                "Concentrated UserLoginFailed or STS authentication failures recorded in unified audit logs.",
                "통합 감사 로그에서 STS 토큰 발급·로그인 실패가 집중 관측되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Correlate with Entra Sign-in brute-force/spray events and verify client IP reputation.",
                "Entra 로그인 로그의 스프레이·무차별 대입 결과와 연계해 출발지 IP를 확인하세요.",
            ),
        },

        // ── Azure ARM & Cross-Plane detections ───────────────────────────────────────
        "observability_blinding" => CategoryExplanation {
            display_name: locale.pick(
                "Observability / Logging Blinding",
                "진단·감사 로그 무력화 (관측 차단)",
            ),
            description: locale.pick(
                "Diagnostic settings, activity log alerts, or monitoring sinks were deleted or disabled in Azure ARM.",
                "Azure ARM에서 진단 설정·활동 로그 경보·모니터링 연동이 삭제 또는 비활성화되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Treat as high-priority defense evasion: restore diagnostic pipelines and audit the caller immediately.",
                "방어 회피(Defense Evasion) 핵심 지표입니다. 진단 설정을 즉시 복구하고 호출 주체를 조사하세요.",
            ),
        },
        "arm_rbac_escalation" | "arm_role_assignment_escalation" => CategoryExplanation {
            display_name: locale.pick(
                "Azure ARM RBAC Privilege Escalation",
                "Azure ARM RBAC 특권 역할 할당",
            ),
            description: locale.pick(
                "Owner, Contributor, User Access Administrator, or custom privileged Azure RBAC role was assigned.",
                "Azure 구독·리소스 그룹에 Owner·Contributor·User Access Administrator 등 고권한 RBAC 역할이 부여되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Verify PIM / IaC deployment provenance and remove unauthorized subscription-scope grants.",
                "승인된 IaC 배포 또는 PIM 요청인지 확인하고 비인가 구독 수준 권한은 즉시 제거하세요.",
            ),
        },
        "arm_listkeys_exfil" => CategoryExplanation {
            display_name: locale.pick(
                "ARM listKeys Secret Extraction",
                "ARM listKeys 비밀키 추출",
            ),
            description: locale.pick(
                "Direct `listKeys` control-plane call retrieved Storage, Cognitive Services, or AI account access keys.",
                "스토리지·Cognitive Services·Azure OpenAI 계정의 액세스 키를 직접 조회(`listKeys`)했습니다.",
            ),
            triage_guidance: locale.pick(
                "Rotate accessed keys immediately and enforce Entra RBAC with `disableLocalAuth` where supported.",
                "조회된 키를 즉시 회전하고 로컬 키 인증 비활성화(`disableLocalAuth`) 및 Entra RBAC 전환을 권장합니다.",
            ),
        },
        "arm_ai_provisioning" => CategoryExplanation {
            display_name: locale.pick(
                "Azure AI / Cognitive Provisioning",
                "Azure AI·Cognitive 리소스 프로비저닝",
            ),
            description: locale.pick(
                "Creation of Azure OpenAI / Cognitive Services accounts or model deployments (watched for LLMjacking / AP-16).",
                "Azure OpenAI·Cognitive Services 계정 또는 모델 배포가 생성되었습니다(LLMjacking·AP-16 감시 대상).",
            ),
            triage_guidance: locale.pick(
                "Confirm approved workload provisioning and check for cross-subscription sprawl or sudden quota spikes.",
                "승인된 AI 워크로드 배포인지 확인하고 다중 구독 동시 생성·비정상 토큰 과금(LLMjacking) 여부를 점검하세요.",
            ),
        },
        "ap16_killchain" | "cross_plane_killchain" => CategoryExplanation {
            display_name: locale.pick(
                "Cross-Plane Kill-Chain (AP-16)",
                "교차 플레인 킬체인 (AP-16)",
            ),
            description: locale.pick(
                "Correlated attack sequence spanning identity compromise (Entra), persistence/exfil (M365), and cloud control-plane abuse (ARM).",
                "신원 침해(Entra) → 영속화/유출(M365) → 클라우드 리소스 악용(ARM)으로 이어지는 교차 플레인 공격 사슬이 탐지되었습니다.",
            ),
            triage_guidance: locale.pick(
                "Declare a P1 incident: isolate shared actors/IPs across all planes and execute the remediation checklist.",
                "최우선(P1) 보안 사고로 격상하고 공유 행위자·IP를 전 플레인에서 즉시 격리한 뒤 조치 체크리스트를 실행하세요.",
            ),
        },

        // ── Extended streaming categories & Custom rule fallback ─────────────────────
        other => {
            if let Some(ext) = super::sp_secret_sheet::describe_extended_category(other, locale) {
                ext
            } else if other.starts_with("rule:")
                || other.starts_with("sig:")
                || other.contains("custom")
            {
                CategoryExplanation {
                    display_name: locale.pick("Custom Threat Rule Match", "사용자 정의 위협 규칙 탐지"),
                    description: locale.pick(
                        "Matched a user-configured or built-in custom text/JSON log threat signature.",
                        "커스텀 로그 분석기의 내장 또는 사용자 정의 위협 시그니처 규칙에 매칭되었습니다.",
                    ),
                    triage_guidance: locale.pick(
                        "Inspect the Forensic Timeline detail column for matched tokens and source file lines.",
                        "포렌식 타임라인 시트의 상세 내역 및 원본 파일 위치를 확인해 오탐 여부를 판별하세요.",
                    ),
                }
            } else {
                CategoryExplanation {
                    display_name: locale.pick("Security Detection Signal", "보안 이상 탐지 유형"),
                    description: locale.pick(
                        "Security anomaly category emitted by the streaming detection engine for triage.",
                        "스트리밍 보안 탐지 엔진에서 이상 행위로 분류·집계한 탐지 유형입니다.",
                    ),
                    triage_guidance: locale.pick(
                        "Review matching rows in the Forensic Timeline sheet and cross-check affected actors.",
                        "포렌식 타임라인 시트에서 해당 유형의 상세 증적과 연관 행위자를 함께 확인하세요.",
                    ),
                }
            }
        }
    }
}

/// Returns a bilingual human-readable explanation for every metric key rendered in the
/// `Plane Metrics` (`플레인별 지표`) sheet.
pub(super) fn describe_plane_metric(plane: &str, metric: &str, locale: WorkbookLocale) -> String {
    let key = metric.trim().to_ascii_lowercase();
    if let Some(rule_name) = metric.strip_prefix("rule:") {
        return if locale == WorkbookLocale::Ko {
            format!("커스텀 위협 규칙 '{rule_name}'에 매칭된 로그 행 수입니다.")
        } else {
            format!("Log rows matched by custom threat rule '{rule_name}'.")
        };
    }

    let desc = match key.as_str() {
        // Common
        "records_evaluated" | "rows_evaluated" | "signins_evaluated" | "audit_events" | "activity_events" => locale.pick(
            "Total parsed log events evaluated within the analysis window for this plane.",
            "해당 플레인에서 파싱되어 분석 윈도우 내 보안 규칙 평가 대상이 된 전체 이벤트 수입니다.",
        ),
        // Entra ID Sign-in metrics
        "success_count" => locale.pick(
            "Sign-in events that completed successfully (error code 0).",
            "오류 코드 0으로 정상 인증 완료된 로그인 이벤트 건수입니다.",
        ),
        "credential_failure_count" => locale.pick(
            "Sign-in attempts that failed due to invalid password, unknown user, or account lockout.",
            "비밀번호 오류, 미존재 계정, 계정 잠금 등 자격증명 문제로 실패한 로그인 시도 건수입니다.",
        ),
        "benign_noise_suppressed" => locale.pick(
            "Expected operational noise (e.g., silent token refresh / non-security interruptions) filtered before alerting.",
            "정상 운영 노이즈(자동 토큰 갱신, 비보안성 중단 등)로 분류되어 오탐 방지를 위해 제외된 건수입니다.",
        ),
        "high_risk_events" | "risky_signins" => locale.pick(
            "Sign-in events flagged with Entra ID Protection risk state or medium/high risk level.",
            "Entra ID Protection 위험 상태(atRisk/compromised) 또는 중·고위험 등급이 부여된 로그인 이벤트 수입니다.",
        ),
        "high_risk_compromises" => locale.pick(
            "Subset of high-risk sign-ins that actually succeeded (immediate compromise triage target).",
            "고위험 판정을 받았음에도 실제로 로그인에 성공한 건수입니다(최우선 침해 조사 대상).",
        ),
        "spray_ips_detected" => locale.pick(
            "Distinct source IPs observed failing authentication across many different accounts (password spray).",
            "다수의 서로 다른 계정에 반복 인증 실패(패스워드 스프레이)를 유발한 고유 출발지 IP 수입니다.",
        ),
        "spray_ips_compromised" => locale.pick(
            "Password-spray source IPs that also achieved at least one successful sign-in.",
            "패스워드 스프레이 출발지 IP 중 1개 이상 계정에서 실제 로그인 성공까지 이어진 IP 수입니다.",
        ),
        "nat_proxy_dampened_ips" => locale.pick(
            "Shared corporate NAT/proxy IPs dampened from spray alerts because high legitimate success ratio outweighed failures.",
            "정상 로그인 성공 비율이 높아 사내 공용 NAT·프록시로 판별되어 스프레이 오탐에서 완화된 IP 수입니다.",
        ),
        "impossible_travel_users" => locale.pick(
            "Distinct accounts with physically impossible rapid sign-ins from distant geographic locations.",
            "짧은 시간 내 원거리 국가·좌표 간 불가능한 이동 로그인이 탐지된 고유 계정 수입니다.",
        ),
        "mfa_fatigue_users" => locale.pick(
            "Distinct accounts targeted by repeated MFA approval denials or timeouts (prompt bombing).",
            "반복된 MFA 승인 거부·타임아웃(MFA 피로 공격)이 관측된 고유 계정 수입니다.",
        ),
        "post_denial_breakout_users" => locale.pick(
            "Distinct accounts that succeeded in signing in shortly after repeated auth/MFA/CA denials.",
            "반복 인증·MFA·CA 차단 직후 로그인 돌파에 성공한 고유 계정 수입니다.",
        ),
        "ropc_bypass_events" => locale.pick(
            "Sign-in events using legacy ROPC password flow that can bypass interactive MFA controls.",
            "대화형 MFA를 우회할 수 있는 레거시 ROPC 인증 흐름이 사용된 로그인 건수입니다.",
        ),
        "mfa_less_ai_app_events" => locale.pick(
            "Successful sign-ins to AI, developer, or cloud portals without MFA satisfied.",
            "AI·개발·클라우드 포털에 MFA 미적용 상태로 로그인에 성공한 건수입니다.",
        ),
        "evicted_actors" => locale.pick(
            "Inactive actor state slots evicted via LRU cap to keep streaming memory strictly bounded.",
            "스트리밍 메모리 상한을 유지하기 위해 LRU 방식으로 정리된 비활성 행위자 상태 슬롯 수입니다.",
        ),
        // M365 / Entra Directory Audit metrics
        "distinct_workloads" => locale.pick(
            "Number of unique Microsoft 365 / Entra audit workloads observed (e.g., Core Directory, Exchange, SharePoint).",
            "감사 로그에서 관측된 고유 워크로드 수입니다(예: Core Directory, Exchange, SharePoint 등).",
        ),
        "entra_persistence_events" => locale.pick(
            "Directory audit events adding app secrets, certificates, or credentials to Applications/Service Principals.",
            "애플리케이션·서비스 주체에 시크릿·인증서·키를 추가한 영속성 확보 의심 감사 이벤트 건수입니다.",
        ),
        "oauth_consent_and_grant_events" => locale.pick(
            "OAuth app consent, AppRoleAssignment, or delegated API permission grant audit events.",
            "OAuth 앱 동의, AppRoleAssignment 및 API 권한 부여 감사 이벤트 건수입니다.",
        ),
        "role_escalation_events" | "role_assignments" => locale.pick(
            "Privileged directory or Azure RBAC role assignment events.",
            "전역·특권 디렉터리 역할 또는 Azure RBAC 고권한 역할 할당 이벤트 건수입니다.",
        ),
        "inbox_or_forwarding_rule_events" | "inbox_rules_created" => locale.pick(
            "Exchange inbox rule or external mail forwarding creation/modification events.",
            "Exchange 사서함 자동 전달·이동·숨김 규칙 생성 또는 변경 이벤트 건수입니다.",
        ),
        "mass_mail_harvest_users" => locale.pick(
            "Distinct actors exceeding the bulk mail access threshold.",
            "대량 메일 조회·수집 임계치를 초과한 고유 행위자 수입니다.",
        ),
        "mass_file_download_users" => locale.pick(
            "Distinct actors exceeding the SharePoint/OneDrive bulk file download threshold.",
            "SharePoint·OneDrive 대량 파일 다운로드 임계치를 초과한 고유 행위자 수입니다.",
        ),
        "hard_delete_events" => locale.pick(
            "Permanent/hard deletion audit events across mail, files, or directory objects.",
            "메일·파일·디렉터리 개체의 영구 삭제(HardDelete) 감사 이벤트 건수입니다.",
        ),
        "dlp_rule_match_events" => locale.pick(
            "Data Loss Prevention (DLP) policy violation or alert matches.",
            "민감 정보 유출 방지(DLP) 정책에 매칭된 이벤트 건수입니다.",
        ),
        "ephemeral_app_secret_chains" => locale.pick(
            "Rapid add-secret-then-remove-secret chains on an application (classic stealth credential abuse).",
            "앱 시크릿을 추가한 직후 단시간 내 삭제해 흔적을 감추는 은닉 자격증명 악용 체인 건수입니다.",
        ),
        // Azure ARM metrics
        "arm_rows_seen" => locale.pick(
            "Total Azure Resource Manager (ARM) Activity Log records processed.",
            "분석된 전체 Azure Resource Manager(ARM) 활동 로그 행 수입니다.",
        ),
        "distinct_subscriptions" => locale.pick(
            "Unique Azure subscriptions observed in ARM Activity Logs.",
            "ARM 활동 로그에서 관측된 고유 Azure 구독 수입니다.",
        ),
        "ai_accounts_created" => locale.pick(
            "Azure OpenAI / Cognitive Services accounts created during the window.",
            "분석 기간 중 생성된 Azure OpenAI·Cognitive Services 계정 수입니다.",
        ),
        "ai_deployments_created" => locale.pick(
            "AI model deployments created inside Cognitive Services / OpenAI accounts.",
            "Azure OpenAI·Cognitive Services 내 생성된 AI 모델 배포 건수입니다.",
        ),
        "ai_listkeys_calls" => locale.pick(
            "Control-plane `listKeys` API calls extracting AI/Storage account access keys.",
            "AI·스토리지 계정의 비밀키를 조회하는 `listKeys` 컨트롤 플레인 호출 건수입니다.",
        ),
        "cross_sub_ai_sprawl_actors" => locale.pick(
            "Actors provisioning AI accounts/deployments across multiple subscriptions (AP-16 LLMjacking indicator).",
            "다수 구독에 걸쳐 동시에 AI 리소스를 확산 생성한 행위자 수입니다(AP-16 LLMjacking 지표).",
        ),
        // Custom log metrics
        "error_rows" => locale.pick(
            "Custom log rows classified at ERROR/CRITICAL severity.",
            "커스텀 로그에서 ERROR·CRITICAL 수준으로 분류된 행 수입니다.",
        ),
        "warning_rows" => locale.pick(
            "Custom log rows classified at WARN/WARNING severity.",
            "커스텀 로그에서 WARN·WARNING 수준으로 분류된 행 수입니다.",
        ),
        "threat_matched_rows" => locale.pick(
            "Custom log rows matching one or more security threat signatures.",
            "1개 이상의 보안 위협 시그니처 규칙에 매칭된 커스텀 로그 행 수입니다.",
        ),
        "invalid_client_secret_count" => locale.pick(
            "Service Principal sign-ins failing with AADSTS7000215 (invalid/revoked client secret).",
            "잘못되거나 폐기된 클라이언트 시크릿(AADSTS7000215)으로 실패한 SP 로그인 건수입니다.",
        ),
        "expired_client_secret_count" => locale.pick(
            "Service Principal sign-ins failing with AADSTS7000222 (expired client secret).",
            "만료된 클라이언트 시크릿(AADSTS7000222)으로 실패한 SP 로그인 건수입니다.",
        ),
        "invalid_client_cert_count" => locale.pick(
            "Service Principal sign-ins failing with certificate/assertion errors (700027/7000274/7000218).",
            "SP 인증서 또는 클라이언트 어설션 오류(700027/7000274/7000218)로 실패한 건수입니다.",
        ),
        "unregistered_app_probe_count" => locale.pick(
            "Authentication attempts targeting unregistered Application/SP IDs (AADSTS700016).",
            "미등록 앱·SP 식별자를 겨냥한 인증 시도(AADSTS700016) 건수입니다.",
        ),
        "sp_secret_replay_events" => locale.pick(
            "Service Principal multi-IP replay and revoked-secret retry events detected.",
            "탐지된 Service Principal 시크릿 다중 IP 재사용 및 폐기 시크릿 재시도 건수입니다.",
        ),
        "script_ua_anomalies" => locale.pick(
            "Human sign-ins observed with automated script/CLI User-Agent strings.",
            "자동화 스크립트·CLI User-Agent가 관측된 사용자 로그인 건수입니다.",
        ),
        "mfa_block_to_sf_bypass_events" => locale.pick(
            "Accounts bypassing MFA via single-factor sign-in within 24h after an MFA challenge.",
            "MFA 요구 차단 후 24시간 내 단일요소 로그인 우회에 성공한 건수입니다.",
        ),
        "cognitive_token_events" => locale.pick(
            "Tokens acquired for Azure Cognitive Services / OpenAI audience from script, ROPC, or SP.",
            "스크립트·ROPC·SP 컨텍스트에서 AI/Cognitive Services 대상 토큰을 발급받은 건수입니다.",
        ),
        "batch_relogin_ips" => locale.pick(
            "Non-NAT source IPs showing batch re-login bursts (>=3 users within 5m).",
            "5분 내 3명 이상 일괄 재로그인이 관측된 비NAT 출발지 IP 수입니다.",
        ),
        "parallel_client_bursts" => locale.pick(
            "Accounts authenticating across >=2 distinct clients within 1 second.",
            "1초 이내에 2개 이상의 클라이언트로 병렬 로그인한 건수입니다.",
        ),
        "distributed_spray_waves" => locale.pick(
            "60-minute distributed password-spray waves across >=4 IPs and >=6 users.",
            "60분 내 4+ IP × 6+ 계정에 걸쳐 관측된 분산 패스워드 스프레이 파동 수입니다.",
        ),
        "mfa_fatigue_compromises" => locale.pick(
            "MFA fatigue bursts (>=3 denials) followed by successful sign-in within 15m.",
            "MFA 피로 공격(거부 3회+) 직후 15분 내 로그인 성공으로 격상된 침해 건수입니다.",
        ),
        "sp_secret_tracked_count" => locale.pick(
            "Distinct Service Principal / KeyId credentials tracked across sign-in and audit logs.",
            "로그인·감사 로그 전반에서 수명주기가 추적된 고유 SP·KeyId 자격증명 수입니다.",
        ),
        "suspicious_secret_naming_events" => locale.pick(
            "Entra credentials added with suspicious temporary/debug display names.",
            "임시·디버그성 의심 표시명으로 추가된 Entra 자격증명 건수입니다.",
        ),
        "external_sharing_events" => locale.pick(
            "External or anonymous SharePoint/OneDrive sharing links created.",
            "생성된 외부·익명 SharePoint/OneDrive 공유 링크 건수입니다.",
        ),
        "highest_risk_vba_events" => locale.pick(
            "Highest-risk VBA macro execution attempts blocked by M365.",
            "M365에서 차단된 최고위험 VBA 매크로 실행 시도 건수입니다.",
        ),
        _ => {
            return if locale == WorkbookLocale::Ko {
                format!("{plane} 플레인에서 집계된 세부 보안·운영 카운터({metric})입니다.")
            } else {
                format!("Detailed telemetry/detection counter '{metric}' recorded on the {plane} plane.")
            };
        }
    };
    desc.to_string()
}

/// Returns a bilingual explanation for each metadata field in `Scan Overview` (`스캔 실행 메타`).
pub(super) fn describe_scan_field(field_id: &str, locale: WorkbookLocale) -> &'static str {
    match field_id {
        "schema" => locale.pick(
            "Canonical machine-readable summary schema version emitted by the analyzer.",
            "분석 엔진이 생성한 표준 요약 스키마 버전입니다.",
        ),
        "tool_version" => locale.pick(
            "Analyzer CLI binary version used for this run.",
            "이 보고서를 생성한 fdai-log 분석기 바이너리 버전입니다.",
        ),
        "generated_at_utc" => locale.pick(
            "UTC timestamp when the report was produced.",
            "보고서가 생성된 UTC 기준 시각입니다.",
        ),
        "privacy_boundary" => locale.pick(
            "Zero-PII mode hashes actors/IPs with a per-run HMAC-SHA256 key; offline IOC mode keeps raw values locally.",
            "Zero-PII 모드는 행위자·IP를 실행별 임시 HMAC-SHA256으로 가명화해 외부 공유 안전성을 보장합니다.",
        ),
        "raw_file_persisted" => locale.pick(
            "Indicates whether source archives/logs were copied or extracted to disk (`false` = zero-extraction streaming).",
            "원본 로그·압축 파일을 디스크에 복사·해제했는지 여부입니다(false = 무해제 스트리밍 분석).",
        ),
        "from_utc" => locale.pick(
            "Inclusive start of the requested UTC analysis window (`ALL` = full archive span).",
            "요청된 UTC 분석 시작 시각입니다(ALL = 전체 로그 기간 분석).",
        ),
        "to_utc" => locale.pick(
            "Inclusive end of the requested UTC analysis window (`ALL` = full archive span).",
            "요청된 UTC 분석 종료 시각입니다(ALL = 전체 로그 기간 분석).",
        ),
        "buffer_hours" => locale.pick(
            "Look-back hours before Window Start used to warm actor/IP correlation state without inflating alerts.",
            "윈도우 시작 직전 몇 시간의 로그를 사전 상태 워밍업에 반영했는지 나타냅니다(경계 누락 방지).",
        ),
        "files_scanned" => locale.pick(
            "Total log files and inner archive members streamed (excluding incomplete `.part`/`.crdownload`/manifest files).",
            "스트리밍으로 스캔한 로그 파일 및 압축 내부 항목 수입니다(.part·매니페스트 등 비로그 제외).",
        ),
        "total_rows_seen" => locale.pick(
            "All raw JSONL/CSV lines read across every scanned file before window filtering.",
            "모든 스캔 파일에서 읽은 전체 원본 로그 행 수입니다(윈도우 필터 적용 전).",
        ),
        "in_window_rows" => locale.pick(
            "Rows falling inside the target analysis window that contributed to detections and KPIs.",
            "분석 윈도우 범위에 포함되어 실제 탐지 및 KPI 집계에 반영된 행 수입니다.",
        ),
        "prewarm_rows" => locale.pick(
            "Rows in the pre-warm buffer used only to seed baseline actor/IP history (no standalone alerts emitted).",
            "Pre-warm 버퍼 구간에서 행위자·IP 이력 초기화에만 사용된 행 수입니다(단독 경보 미발생).",
        ),
        "skipped_out_of_window_rows" => locale.pick(
            "Rows outside both the analysis window and pre-warm buffer that were skipped.",
            "분석 윈도우 및 Pre-warm 구간 밖이어서 건너뛴 행 수입니다.",
        ),
        "malformed_rows" => locale.pick(
            "Lines that failed JSON/CSV parsing (`0` indicates 100% schema fidelity across the dataset).",
            "JSON/CSV 파싱에 실패한 행 수입니다(0이면 전체 로그 스키마가 손실 없이 파싱됨).",
        ),
        "elapsed_ms" => locale.pick(
            "Wall-clock streaming analysis duration in milliseconds.",
            "전체 스트리밍 분석에 소요된 실제 경과 시간(밀리초)입니다.",
        ),
        "shared_ip_bridges" => locale.pick(
            "Distinct suspicious source IPs observed across two or more security planes (e.g., Entra + M365/ARM).",
            "2개 이상 보안 플레인(예: Entra + M365/ARM)에서 공통으로 관측된 의심 출발지 IP 브릿지 수입니다.",
        ),
        "shared_actor_bridges" => locale.pick(
            "Distinct flagged actors observed across two or more security planes.",
            "2개 이상 보안 플레인에서 공통으로 이상 활동이 탐지된 행위자 브릿지 수입니다.",
        ),
        "extended_148_findings_count" => locale.pick(
            "Cross-plane correlated findings evaluated by the Extended-148 attack-path rule pack.",
            "확장 148 공격경로 규칙 팩에서 도출된 교차 플레인 위협 탐지 건수입니다.",
        ),
        "bitemporal_edges_count" => locale.pick(
            "Time-ordered causal correlation edges linking actor, IP, and target entities across event/recorded time.",
            "이벤트 시각과 기록 시각을 함께 반영해 행위자·IP·대상 리소스를 연결한 Bitemporal 상관 엣지 수입니다.",
        ),
        _ => locale.pick(
            "Execution provenance metadata field.",
            "스캔 실행 및 감사 재현 메타데이터 항목입니다.",
        ),
    }
}

/// Returns a bilingual display label and explanation for daily anomaly hint tokens shown in the
/// `Daily Anomalies` (`일별 이상 추이`) sheet.
pub(super) fn describe_daily_hint(hint: &str, locale: WorkbookLocale) -> (&'static str, &'static str) {
    match hint.trim().to_ascii_lowercase().as_str() {
        "ca_blocked" => (
            locale.pick("CA Policy Blocked", "조건부 액세스 차단"),
            locale.pick(
                "Sign-in denied by an Entra Conditional Access policy (e.g., error 53003/53000/53002).",
                "Entra 조건부 액세스(CA) 정책에 의해 차단된 로그인 행 수입니다(비관리 기기·차단 위치 등).",
            ),
        ),
        "invalid_client_secret" => (
            locale.pick("Invalid Client Secret", "앱 시크릿·자격증명 오류"),
            locale.pick(
                "Service principal or app authentication failed due to expired or invalid client secret/cert.",
                "만료되었거나 잘못된 클라이언트 시크릿·인증서로 실패한 앱 인증 행 수입니다.",
            ),
        ),
        "cred_fail" | "credential_failure" => (
            locale.pick("Credential Failure", "자격증명 인증 실패"),
            locale.pick(
                "Sign-in failed due to wrong password, invalid username, or locked account.",
                "비밀번호 오류, 미존재 계정 또는 계정 잠금으로 실패한 로그인 행 수입니다.",
            ),
        ),
        "mfa_denied" => (
            locale.pick("MFA Denied / Timed Out", "MFA 거부·시간 초과"),
            locale.pick(
                "Multi-factor authentication challenge was rejected, cancelled, or expired.",
                "MFA 승인 요청이 사용자에 의해 거부되었거나 시간 초과로 실패한 행 수입니다.",
            ),
        ),
        "ropc_bypass" => (
            locale.pick("ROPC Legacy Auth", "레거시 ROPC 인증"),
            locale.pick(
                "Sign-in using legacy ROPC password grant flow without interactive MFA.",
                "대화형 MFA를 거치지 않는 레거시 ROPC 인증 흐름이 관측된 행 수입니다.",
            ),
        ),
        "mfa_less_ai_app" => (
            locale.pick("MFA-less AI App Sign-in", "MFA 미적용 AI 앱 로그인"),
            locale.pick(
                "Successful authentication to AI/developer/cloud portal without MFA claim.",
                "AI·개발·클라우드 앱에 MFA 없이 성공한 로그인 행 수입니다.",
            ),
        ),
        "high_risk_signin" => (
            locale.pick("High-Risk Sign-in", "고위험 로그인 신호"),
            locale.pick(
                "Sign-in flagged with Entra ID Protection risk state or medium/high risk level.",
                "Entra ID Protection 위험 상태 또는 중·고위험 등급이 부여된 로그인 행 수입니다.",
            ),
        ),
        "entra_app_secret_persistence" => (
            locale.pick("App Secret Added", "앱 시크릿·인증서 추가"),
            locale.pick(
                "Directory audit recorded credential addition on an Entra Application/SP.",
                "디렉터리 감사에서 앱·서비스 주체 시크릿/인증서 추가가 관측된 행 수입니다.",
            ),
        ),
        "oauth_consent_and_grants" => (
            locale.pick("OAuth Grant / Consent", "OAuth 앱 권한 부여"),
            locale.pick(
                "Directory audit recorded OAuth consent or application role grant.",
                "디렉터리 감사에서 OAuth 동의 또는 앱 권한 부여가 관측된 행 수입니다.",
            ),
        ),
        "privileged_role_escalation" => (
            locale.pick("Privileged Role Grant", "특권 관리자 역할 할당"),
            locale.pick(
                "Directory audit recorded assignment to a privileged Entra role.",
                "디렉터리 감사에서 특권 관리자 역할 할당이 관측된 행 수입니다.",
            ),
        ),
        "entra_ca_policy_tampering" => (
            locale.pick("CA Policy Changed", "조건부 액세스 정책 변경"),
            locale.pick(
                "Directory audit recorded modification or deletion of a CA policy or named location.",
                "디렉터리 감사에서 조건부 액세스 정책 또는 신뢰 위치 변경·삭제가 관측된 행 수입니다.",
            ),
        ),
        "entra_mfa_method_tampering" => (
            locale.pick("MFA Method Changed", "MFA 인증 수단 변경"),
            locale.pick(
                "Directory audit recorded registration, change, or reset of user MFA/security info.",
                "디렉터리 감사에서 사용자 MFA·보안 인증 수단 등록·변경이 관측된 행 수입니다.",
            ),
        ),
        "entra_federation_backdoor" => (
            locale.pick("Federation Changed", "도메인 페더레이션 변경"),
            locale.pick(
                "Directory audit recorded tenant domain federation or trust update.",
                "디렉터리 감사에서 테넌트 도메인 페더레이션·신뢰 구성 변경이 관측된 행 수입니다.",
            ),
        ),
        "entra_app_owner_hijack" => (
            locale.pick("App Owner Added", "앱 소유자 추가"),
            locale.pick(
                "Directory audit recorded a new owner added to an Application or Service Principal.",
                "디렉터리 감사에서 앱·서비스 주체 신규 소유자 추가가 관측된 행 수입니다.",
            ),
        ),
        "exchange_bec_inbox_rule" | "inbox_rule" => (
            locale.pick("Inbox / Forwarding Rule", "사서함 전달·숨김 규칙"),
            locale.pick(
                "Mailbox inbox rule or forwarding configuration change.",
                "사서함 자동 전달·숨김 규칙 변경 이벤트 행 수입니다.",
            ),
        ),
        "dlp_rule_match" => (
            locale.pick("DLP Rule Match", "DLP 정책 매칭"),
            locale.pick(
                "Data Loss Prevention policy rule triggered.",
                "DLP 데이터 유출 방지 규칙에 매칭된 이벤트 행 수입니다.",
            ),
        ),
        "privileged_or_persistence" => (
            locale.pick("Privileged / Persistence Op", "특권·영속성 변경 작업"),
            locale.pick(
                "High-sensitivity RBAC, credential, or persistence operation detected in raw audit rows.",
                "원본 감사 행에서 특권 권한 부여·자격증명·영속성 변경 작업이 감지된 건수입니다.",
            ),
        ),
        "exfil_or_destruction" => (
            locale.pick("Exfil / Deletion Op", "유출·삭제 의심 작업"),
            locale.pick(
                "Bulk download, forwarding, or hard-delete operation detected in raw audit rows.",
                "대량 다운로드·자동 전달·영구 삭제 등 유출/파괴 의심 작업이 감지된 건수입니다.",
            ),
        ),
        "threat_signature" => (
            locale.pick("Custom Threat Match", "커스텀 위협 시그니처"),
            locale.pick(
                "Custom log row matched a configured threat rule.",
                "커스텀 로그 행이 위협 시그니처 규칙에 매칭된 건수입니다.",
            ),
        ),
        "error_log" => (
            locale.pick("Error Log Row", "오류(ERROR) 로그"),
            locale.pick(
                "Custom log row logged at ERROR/CRITICAL level.",
                "커스텀 로그에서 ERROR·CRITICAL 등급으로 기록된 행 수입니다.",
            ),
        ),
        "expired_client_secret" => (
            locale.pick("Expired SP Secret (7000222)", "만료 SP 시크릿(7000222)"),
            locale.pick(
                "Service Principal attempted sign-in with an expired client secret (7000222).",
                "만료된 클라이언트 시크릿(7000222)으로 SP 인증을 시도한 건수입니다.",
            ),
        ),
        "invalid_client_cert" => (
            locale.pick("Invalid SP Certificate", "SP 인증서·어설션 오류"),
            locale.pick(
                "Service Principal sign-in failed with invalid certificate/assertion (700027/7000274/7000218).",
                "SP 인증서 또는 어설션 오류(700027/7000274/7000218)가 발생한 건수입니다.",
            ),
        ),
        "unregistered_app_probe" => (
            locale.pick("Unregistered App Probe (700016)", "미등록 앱 탐색(700016)"),
            locale.pick(
                "Sign-in targeted an unregistered Application/SP ID (700016).",
                "미등록 앱·SP ID를 겨냥한 인증 시도(700016) 건수입니다.",
            ),
        ),
        "oidc_fic" => (
            locale.pick("OIDC FIC Change", "OIDC FIC 변경"),
            locale.pick(
                "Directory audit event modifying Federated Identity Credentials.",
                "OIDC 연합 자격증명(FIC)을 추가·변경한 감사 이벤트 건수입니다.",
            ),
        ),
        "named_location" => (
            locale.pick("CA Named Location Change", "CA Named Location 변경"),
            locale.pick(
                "Conditional Access Named Location IP ranges were modified.",
                "조건부 액세스 Named Location IP 대역이 변경된 감사 이벤트 건수입니다.",
            ),
        ),
        "tap_issued" => (
            locale.pick("TAP Issued", "임시 액세스 패스(TAP) 발급"),
            locale.pick(
                "Temporary Access Pass was issued or modified in Directory Audits.",
                "임시 액세스 패스(TAP)가 발급·변경된 감사 이벤트 건수입니다.",
            ),
        ),
        _ => (
            locale.pick("Anomaly Signal Hint", "이상 후보 힌트"),
            locale.pick(
                "Row-level anomaly signal hint aggregated into the UTC daily histogram.",
                "UTC 일별 이상 추이 집계에 반영된 행 단위 이상 힌트 토큰입니다.",
            ),
        ),
    }
}

/// Builds the dedicated `Glossary & Guide` (`유형·지표 설명`) reference sheet so executives and
/// analysts can read every KPI formula, risk score scale, triage tier, daily hint, observed
/// detection category, and plane metric directly inside the Excel workbook.
pub(super) fn build_glossary_sheet(
    summary: &LogCliSummaryInput,
    locale: WorkbookLocale,
) -> DetailSheetSpec {
    let mut rows: Vec<Vec<CellValue>> = Vec::new();

    let sec_kpi = locale.pick("KPI & Scoring", "KPI · 점수 기준");
    let sec_hint = locale.pick("Daily Hint", "일별 이상 힌트");
    let sec_cat = locale.pick("Detection Category", "탐지 유형");
    let sec_metric = locale.pick("Plane Metric", "플레인별 지표");

    let push_row = |rows: &mut Vec<Vec<CellValue>>,
                    section: &str,
                    key: &str,
                    name: &str,
                    desc: &str,
                    action: &str| {
        rows.push(vec![
            CellValue::text(section),
            CellValue::text(key),
            CellValue::text(name),
            CellValue::text(desc),
            CellValue::text(action),
        ]);
    };

    // 1. Core KPI & scoring guide (always present)
    push_row(
        &mut rows,
        sec_kpi,
        "signals_emitted",
        locale.pick("Security Signals", "탐지 보안 신호"),
        locale.pick(
            "Exact total count of security detections across all planes and categories (never truncated by timeline sampling cap).",
            "전체 플레인·유형에서 탐지된 보안 신호의 실제 누적 합계입니다(포렌식 타임라인 표본 상한으로 절삭되지 않은 정확한 총합).",
        ),
        locale.pick(
            "Review breakdown in 'Detection Categories' sorted by count and triage Critical tiers first.",
            "'탐지 유형별 현황' 시트에서 유형별 비중을 확인하고 '긴급' 등급 항목부터 우선 점검하세요.",
        ),
    );
    push_row(
        &mut rows,
        sec_kpi,
        "max_score_x100",
        locale.pick("Peak Risk Score (0.00 - 10.00)", "최고 위험 점수 (0.00 ~ 10.00)"),
        locale.pick(
            "Normalized severity score on a 0.00 to 10.00 scale (stored as integer x100). >= 7.50 Critical, 4.00-7.49 Warning, < 4.00 Normal.",
            "0.00~10.00 척도로 정규화된 최고 위협 점수입니다(내부 x100 정수 저장). 7.50 이상 긴급, 4.00~7.49 주의, 4.00 미만 정상 기준입니다.",
        ),
        locale.pick(
            "Sort 'Forensic Timeline' by Risk Score descending to inspect the highest-impact events immediately.",
            "'포렌식 타임라인' 시트를 위험 점수 내림차순으로 정렬해 최고 점수 이벤트를 즉시 확인하세요.",
        ),
    );
    push_row(
        &mut rows,
        sec_kpi,
        "triage_tier",
        locale.pick("Triage Tier (Critical / Warning / Info)", "위험 등급 (긴급 / 주의 / 관측)"),
        locale.pick(
            "Critical: compromise, secret/CA/MFA/federation tampering, privilege escalation, killchain, exfil. Warning: spray, brute-force, ROPC, MFA-less AI, OAuth, CA bursts. Info: low-volume baseline telemetry.",
            "긴급: 계정 침해·시크릿/CA/MFA/페더레이션 변조·권한 상승·킬체인·유출. 주의: 스프레이·무차별 대입·ROPC·MFA 미적용 AI·OAuth·CA 대량 차단. 관측: 저위험 기준선 신호.",
        ),
        locale.pick(
            "Escalate all Critical items to immediate incident triage; schedule Warning items for policy hardening.",
            "'긴급' 항목은 즉시 보안 사고 트리아지 대상으로 격상하고, '주의' 항목은 정책 강화 과제로 조치하세요.",
        ),
    );
    push_row(
        &mut rows,
        sec_kpi,
        "ap16_killchain",
        locale.pick("Cross-Plane Kill-Chain (AP-16)", "교차 킬체인 (AP-16)"),
        locale.pick(
            "Indicates whether correlated signals span identity compromise (Entra), persistence/data abuse (M365), and cloud control-plane escalation/AI sprawl (ARM).",
            "신원 침해(Entra) → 영속화·유출(M365) → 클라우드 컨트롤 플레인·AI 확산(ARM)이 동일 행위자/IP로 연계된 교차 공격 사슬 탐지 여부입니다.",
        ),
        locale.pick(
            "When DETECTED, execute 'Remediation' P1 items immediately and inspect Shared IP/Actor Bridges.",
            "'탐지됨'인 경우 '즉시 조치 체크리스트' 1순위 항목을 즉시 수행하고 공유 IP/행위자 브릿지를 추적하세요.",
        ),
    );
    push_row(
        &mut rows,
        sec_kpi,
        "daily_anomaly_spike",
        locale.pick("Daily Anomaly Rate & Spike Status", "일별 이상 비율 및 급증(Spike) 판정"),
        locale.pick(
            "Anomaly Rate = Anomaly Candidates / Total Rows. Spike ('Critical'/'급증') flags dates >= 2.5x the median daily anomaly volume (and >= 5 rows).",
            "이상 비율 = 이상 후보 행 ÷ 전체 행입니다. 일별 이상 후보가 기간 중위수(Median)의 2.5배 이상(최소 5건)이면 '급증'으로 표시됩니다.",
        ),
        locale.pick(
            "Focus timeline filtering on Spike dates and inspect 'Top Anomaly Hints' to identify the driving cause.",
            "'급증' 표시 일자를 중심으로 '주요 이상 힌트'와 포렌식 타임라인을 집중 조회하세요.",
        ),
    );
    push_row(
        &mut rows,
        sec_kpi,
        "actor_hmac",
        locale.pick("Pseudonymized Actor ID (HMAC-SHA256)", "가명화 행위자 식별자 (HMAC-SHA256)"),
        locale.pick(
            "Ephemeral per-run HMAC-SHA256 token (`actor_<16hex>` / `ip_<16hex>`). Identical across 'Flagged Actors' and 'Forensic Timeline' for zero-PII cross-sheet correlation.",
            "실행마다 새로 생성되는 임시 HMAC-SHA256 가명 ID(actor_.../ip_...)입니다. '행위자 현황'과 '포렌식 타임라인'이 동일 키를 공유해 PII 없이 교차 추적이 가능합니다.",
        ),
        locale.pick(
            "Copy an actor_... ID from 'Flagged Actors' and filter 'Forensic Timeline' -> Actor; re-run locally with `--local-ioc-detail` only inside an offline IR boundary to resolve real UPN/IP.",
            "'행위자 현황'의 actor_... ID로 '포렌식 타임라인'을 필터링하세요. 실제 계정/IP 확인이 필요하면 오프라인 보안 환경에서만 `--local-ioc-detail` 옵션을 사용하세요.",
        ),
    );
    push_row(
        &mut rows,
        sec_kpi,
        "stratified_timeline",
        locale.pick("Stratified Forensic Timeline", "계층형 포렌식 타임라인 표본"),
        locale.pick(
            "Timeline reserves slots for high-severity/rare events while capping noisy repetitive categories per actor so critical incidents are never evicted.",
            "포렌식 타임라인은 반복 노이즈 유형의 행위자당 표본을 제한하고 고위험·희귀 이벤트를 우선 보존해 핵심 침해 증적이 누락되지 않도록 설계되었습니다.",
        ),
        locale.pick(
            "Use 'Detection Categories' for exact full-dataset counts and 'Forensic Timeline' for chronological evidence inspection.",
            "전체 건수 집계는 '탐지 유형별 현황' 시트를, 시계열 상세 증적 확인은 '포렌식 타임라인' 시트를 참고하세요.",
        ),
    );

    // 2. Daily anomaly hints observed in this report (or core defaults if none)
    let mut observed_hints: BTreeSet<String> = BTreeSet::new();
    for bucket in summary.daily_summary.values() {
        for hint in bucket.hints.keys() {
            observed_hints.insert(hint.clone());
        }
    }
    if observed_hints.is_empty() {
        for default_hint in [
            "ca_blocked",
            "cred_fail",
            "mfa_denied",
            "invalid_client_secret",
            "ropc_bypass",
            "mfa_less_ai_app",
            "high_risk_signin",
        ] {
            observed_hints.insert(default_hint.to_string());
        }
    }
    for hint in &observed_hints {
        let (label, desc) = describe_daily_hint(hint, locale);
        push_row(
            &mut rows,
            sec_hint,
            hint,
            label,
            desc,
            locale.pick(
                "Cross-check spike dates in 'Daily Anomalies' with matching categories in 'Detection Categories'.",
                "'일별 이상 추이' 시트의 급증 일자와 '탐지 유형별 현황' 시트를 함께 대조하세요.",
            ),
        );
    }

    // 3. Detection categories observed in this report (sorted by count descending)
    let mut observed_cats: Vec<(&String, usize)> = summary
        .category_counts
        .iter()
        .map(|(k, &v)| (k, v))
        .collect();
    observed_cats.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    for (cat, _count) in observed_cats {
        let info = describe_category(cat, locale);
        push_row(
            &mut rows,
            sec_cat,
            cat,
            info.display_name,
            info.description,
            info.triage_guidance,
        );
    }

    // 4. Plane metrics observed in this report
    let mut push_plane_metrics = |plane: &str, map: &std::collections::BTreeMap<String, u64>| {
        for metric in map.keys() {
            let desc = describe_plane_metric(plane, metric, locale);
            let key = format!("{plane}.{metric}");
            push_row(
                &mut rows,
                sec_metric,
                &key,
                metric,
                &desc,
                locale.pick(
                    "See exact count and status badge in the 'Plane Metrics' sheet.",
                    "'플레인별 지표' 시트에서 실제 측정 건수와 상태 배지를 확인하세요.",
                ),
            );
        }
    };
    push_plane_metrics("Entra ID", &summary.entra_metrics);
    push_plane_metrics("M365 Audit", &summary.m365_metrics);
    push_plane_metrics("Azure ARM", &summary.arm_metrics);
    if let Some(custom) = &summary.custom_summary {
        for metric in [
            "rows_evaluated",
            "error_rows",
            "warning_rows",
            "threat_matched_rows",
        ] {
            let desc = describe_plane_metric("Custom Log", metric, locale);
            push_row(
                &mut rows,
                sec_metric,
                &format!("Custom Log.{metric}"),
                metric,
                &desc,
                locale.pick(
                    "See exact count in the 'Plane Metrics' sheet.",
                    "'플레인별 지표' 시트에서 측정 건수를 확인하세요.",
                ),
            );
        }
        for rule in custom.threat_rule_hits.keys() {
            let metric = format!("rule:{rule}");
            let desc = describe_plane_metric("Custom Log", &metric, locale);
            push_row(
                &mut rows,
                sec_metric,
                &format!("Custom Log.{metric}"),
                &metric,
                &desc,
                locale.pick(
                    "Inspect matched lines in the 'Forensic Timeline' sheet.",
                    "'포렌식 타임라인' 시트에서 매칭된 상세 로그를 확인하세요.",
                ),
            );
        }
    }

    DetailSheetSpec {
        id: String::from("glossary"),
        name: locale
            .pick("Glossary & Guide", "유형·지표 설명")
            .to_string(),
        title: locale
            .pick(
                "Detection Categories, Metrics & Scoring Guide",
                "탐지 유형 · 보안 지표 · 위험 점수 해설 가이드",
            )
            .to_string(),
        description: locale
            .pick(
                "Reference glossary explaining KPI formulas, risk score tiers, daily anomaly hints, observed detection categories, and per-plane counters.",
                "보고서에 표시된 핵심 KPI 산출 기준, 위험 점수·등급 기준, 일별 이상 힌트, 탐지 유형 및 플레인별 세부 지표의 의미와 확인 방법을 정리한 해설표입니다.",
            )
            .to_string(),
        category: SheetCategory::Governance,
        columns: vec![
            col(
                locale.pick("Section", "구분"),
                ColumnKind::Text,
                Some(16.0),
                Some(22.0),
                false,
                ColumnTotal::Count,
            ),
            col(
                locale.pick("Code / Key", "코드 · 항목"),
                ColumnKind::Text,
                Some(26.0),
                Some(40.0),
                false,
                ColumnTotal::None,
            ),
            col(
                locale.pick("Display Name", "표시명"),
                ColumnKind::Text,
                Some(24.0),
                Some(38.0),
                true,
                ColumnTotal::None,
            ),
            col(
                locale.pick("Explanation & Criteria", "상세 설명 및 산출 기준"),
                ColumnKind::Text,
                Some(46.0),
                Some(74.0),
                true,
                ColumnTotal::None,
            ),
            col(
                locale.pick("Triage & Action Guide", "확인 · 대응 가이드"),
                ColumnKind::Text,
                Some(42.0),
                Some(68.0),
                true,
                ColumnTotal::None,
            ),
        ],
        rows,
        freeze_header: true,
        show_totals_row: false,
    }
}
