// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Sign-in signal & directory audit event classifiers for the Entra log monitor.

use super::*;

pub(super) fn classify_signin_signal_category(
    signal_id: &str,
    kind: ActivitySignalKind,
) -> (&'static str, &'static str, &'static str) {
    if signal_id.starts_with("entra-xtenant-ropc-bypass-") {
        ("cross_tenant_ropc_bypass", "critical", "T1078.004")
    } else if signal_id.starts_with("entra-sp-key-reuse-")
        || signal_id.starts_with("entra-sp-cross-sweep-")
        || signal_id.starts_with("entra-sp-multi-ip-replay-")
    {
        ("sp_secret_replay", "critical", "T1528")
    } else if signal_id.starts_with("entra-sp-script-access-")
        || signal_id.starts_with("entra-sp-multi-app-ip-")
    {
        ("sp_secret_replay", "high", "T1528")
    } else if signal_id.starts_with("entra-proxy-pool-takeover-") {
        ("proxy_pool_takeover", "critical", "T1078.004")
    } else if signal_id.starts_with("entra-device-code-") {
        ("device_code_flow", "high", "T1528")
    } else if signal_id.starts_with("entra-lockout-dos-") {
        ("lockout_dos", "high", "T1499")
    } else if signal_id.starts_with("entra-mfa-xcountry-jump-")
        || signal_id.starts_with("entra-mfa-block-then-sf-")
    {
        ("mfa_bypass_suspect", "critical", "T1556")
    } else if signal_id.starts_with("entra-script-ua-") {
        ("script_ua_anomaly", "high", "T1059")
    } else if signal_id.starts_with("entra-distributed-spray-valid-pwd-") {
        ("password_spray", "high", "T1110.003")
    } else if signal_id.starts_with("entra-distributed-spray-wave-") {
        ("password_spray", "critical", "T1110.003")
    } else if signal_id.starts_with("entra-ip-spray-compromise-") {
        ("password_spray", "critical", "T1110.003")
    } else if signal_id.starts_with("entra-ip-spray-")
        || signal_id.starts_with("entra-user-bruteforce-")
    {
        ("password_spray", "high", "T1110.003")
    } else if signal_id.starts_with("entra-breakout-") {
        ("password_spray", "critical", "T1110.001")
    } else if signal_id.starts_with("entra-impossible-travel-") {
        ("impossible_travel", "critical", "T1078")
    } else if signal_id.starts_with("entra-mfa-fatigue-compromise-") {
        ("mfa_fatigue", "critical", "T1621")
    } else if signal_id.starts_with("entra-mfa-fatigue-") {
        ("mfa_fatigue", "high", "T1621")
    } else if signal_id.starts_with("entra-ca-block-burst-") {
        ("ca_block_burst", "high", "T1078.004")
    } else if signal_id.starts_with("entra-risk-") {
        ("high_risk_signin", "critical", "T1078.004")
    } else if signal_id.contains("sp-secret") || signal_id.contains("secret") {
        ("revoked_sp_secret", "high", "T1528")
    } else if signal_id.contains("ropc") || signal_id.contains("legacy") {
        ("legacy_auth", "high", "T1078")
    } else {
        match kind {
            ActivitySignalKind::RbacEscalation | ActivitySignalKind::StealthPersistenceMutated => {
                ("high_risk_signin", "critical", "T1078.004")
            }
            ActivitySignalKind::DeniedProbeAttempt => ("password_spray", "medium", "T1110"),
            _ => ("signin_anomaly", "medium", "T1078"),
        }
    }
}

/// Findings that need the days before, or the changes around a sign-in: plane, category, MITRE technique.
/// `None` for a finding this screen already shows from the record itself.
pub(super) fn classify_history_signal(signal_id: &str) -> Option<(&'static str, &'static str, &'static str)> {
    const KINDS: [(&'static str, &'static str, &'static str, &'static str); 18] = [
        ("entra-identity-incident-", "entra_signin", "account_attack", "T1078.004"),
        ("entra-account-cluster-", "entra_signin", "account_cluster", "T1078.004"),
        ("entra-sensitive-token-", "entra_signin", "sensitive_token", "T1528"),
        ("entra-blocked-address-success-", "entra_signin", "blocked_address_signin", "T1078.004"),
        ("entra-attacker-ip-return-", "entra_signin", "attacker_address_return", "T1078.004"),
        ("entra-sp-new-source-", "entra_signin", "sp_new_source", "T1528"),
        ("entra-return-after-response-", "entra_signin", "return_after_response", "T1078.004"),
        ("entra-admin-off-network-", "entra_audit", "admin_off_network", "T1078.004"),
        ("entra-persistence-after-signin-", "entra_audit", "persistence_after_signin", "T1098"),
        ("entra-compromised-dismissed-", "entra_audit", "early_risk_dismissal", "T1562.001"),
        ("entra-contained-account-enabled-", "entra_audit", "contained_account_enabled", "T1098"),
        ("entra-owner-then-secret-", "entra_audit", "owner_then_secret", "T1098.001"),
        ("entra-domain-federation-", "entra_audit", "domain_federation_change", "T1484.002"),
        ("entra-auth-policy-", "entra_audit", "auth_policy_change", "T1556"),
        ("entra-mass-account-enable-", "entra_audit", "mass_account_enable", "T1098"),
        ("entra-mfa-removal-burst-", "entra_audit", "mfa_removal_burst", "T1556.006"),
        ("ual-ephemeral-secret-", "entra_audit", "short_lived_secret", "T1098.001"),
        ("ual-temp-secret-name-", "entra_audit", "short_lived_secret", "T1098.001"),
    ];
    KINDS.iter().find(|(p, ..)| signal_id.starts_with(p)).map(|(_, plane, c, m)| (*plane, *c, *m))
}

/// The severity of a finding, on the same scale as the alerts of the Core service.
pub(super) const fn severity_of_score(score: u32) -> &'static str {
    if score >= 650 {
        "critical"
    } else if score >= 500 {
        "high"
    } else {
        "medium"
    }
}

/// Replaces accounts, addresses and names in a finding's text with their pseudonyms. The actor is replaced
/// first, because the name of an application looks like any other word.
pub(super) fn mask_identities(key: &hmac::Key, actor: &str, text: &str) -> String {
    let actor = actor.trim();
    let own_name = pseudonymize_with_key(key, "actor", actor);
    // A name of one or two letters would hit parts of ordinary words.
    let text = if actor.chars().count() < 3 || actor.contains('@') || actor.parse::<std::net::IpAddr>().is_ok() {
        text.to_string()
    } else {
        text.replace(actor, &own_name)
    };
    let mask = |word: &str| {
        if word == own_name {
            own_name.clone()
        } else if word.contains('@') {
            pseudonymize_with_key(key, "actor", word)
        } else if word.parse::<std::net::IpAddr>().is_ok() {
            pseudonymize_with_key(key, "ip", word)
        } else {
            pseudonymize_app(key, word)
        }
    };
    text.split('`')
        .enumerate()
        .map(|(i, part)| {
            if i % 2 == 1 {
                return mask(part);
            }
            part.split_inclusive(char::is_whitespace)
                .map(|word| {
                    let core = word.trim_matches(|c: char| !c.is_alphanumeric());
                    if core.contains('@') || core.parse::<std::net::IpAddr>().is_ok() {
                        word.replace(core, &mask(core))
                    } else {
                        word.to_string()
                    }
                })
                .collect()
        })
        .collect()
}

/// Name (KO, EN) and usual severity of a finding of `classify_history_signal`, for the reports.
#[must_use]
pub fn history_category_name(category: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match category {
        "account_attack" => ("한 계정에서 이어진 공격", "Attack on one account", "critical"),
        "account_cluster" => ("같은 도구로 여러 계정 로그인", "One tool signed in to many accounts", "high"),
        "sensitive_token" => ("스크립트가 중요한 서비스 접근 권한을 받음", "Script got access to a sensitive service", "high"),
        "blocked_address_signin" => ("막아야 할 주소에서 로그인 성공", "Sign-in from a blocked address", "critical"),
        "attacker_address_return" => ("공격에 쓰인 주소에서 로그인", "Sign-in from an attacker's address", "critical"),
        "sp_new_source" => ("앱이 처음 보는 주소에서 로그인", "App signed in from a new address", "high"),
        "return_after_response" => ("대응 뒤 다시 로그인", "Sign-in after the response", "critical"),
        "admin_off_network" => ("회사 네트워크 밖에서 관리 작업", "Admin change from outside the network", "high"),
        "persistence_after_signin" => ("의심스러운 로그인 뒤 재접속 수단 추가", "Way back in after a suspicious sign-in", "critical"),
        "early_risk_dismissal" => ("침해된 계정의 위험 표시 해제", "Risk of a compromised account dismissed", "high"),
        "contained_account_enabled" => ("막은 계정을 다시 켬", "Blocked account switched on again", "critical"),
        "owner_then_secret" => ("앱 소유자가 된 뒤 암호 추가", "New app owner added a secret", "high"),
        "domain_federation_change" => ("도메인 로그인 방식 변경", "Domain federation change", "critical"),
        "auth_policy_change" => ("조직 전체 로그인 정책 변경", "Tenant-wide sign-in policy change", "high"),
        "mass_account_enable" => ("짧은 시간에 계정 여러 개 켬", "Many accounts switched on at once", "high"),
        "mfa_removal_burst" => ("짧은 시간에 인증 수단 여러 개 삭제", "Many sign-in methods removed at once", "critical"),
        "short_lived_secret" => ("잠깐 쓰고 지운 앱 암호", "Short-lived app secret", "critical"),
        _ => return None,
    })
}

/// Summary (KO, EN) and what to do (KO, EN) for the findings of `classify_history_signal`.
pub(super) fn history_category_copy(category: &str) -> [&'static str; 4] {
    match category {
        "account_attack" => [
            "한 계정에서 시작한 공격 단계가 이어졌습니다.",
            "Several steps of one attack on an account followed each other.",
            "이 계정의 세션을 끊고 암호를 바꾼 뒤, 단계에 나온 인증 수단, 앱 비밀값, 역할을 모두 되돌리세요.",
            "End the sessions, change the password, and undo every sign-in method, app secret and role in the steps.",
        ],
        "account_cluster" => [
            "같은 도구가 한 시간 안에 여러 계정으로 MFA 없이 로그인했습니다.",
            "The same tool signed in to several accounts within an hour without MFA.",
            "이 계정들의 세션을 모두 끊고 암호를 바꾸세요. 공격 목록에 같은 암호를 쓴 계정이 더 있는지 확인하세요.",
            "End the sessions of all these accounts, change their passwords, and look for more accounts with the same password.",
        ],
        "sensitive_token" => [
            "암호만으로 로그인한 스크립트가 중요한 서비스의 토큰을 받았습니다.",
            "A script that signed in with only a password got a token for a sensitive service.",
            "세션을 끊고, 그 서비스에서 최근에 읽거나 바꾼 데이터를 확인하세요.",
            "End the sessions and check what was read or changed in that service.",
        ],
        "blocked_address_signin" => [
            "정책이 막기로 한 주소에서 로그인에 성공했습니다.",
            "A sign-in succeeded from an address the policies are meant to block.",
            "세션을 끊고, 이 로그인을 막지 못한 정책의 예외와 대상을 확인하세요.",
            "End the sessions and check the exclusions and scope of the policy that let it through.",
        ],
        "attacker_address_return" => [
            "앞서 공격에 쓰인 주소에서 로그인했습니다.",
            "A sign-in came from an address used in an earlier attack.",
            "본인이 한 로그인인지 확인하고, 아니면 세션을 끊고 그 주소를 막으세요.",
            "Ask whether the person signed in. If not, end the sessions and block the address.",
        ],
        "sp_new_source" => [
            "앱이 처음 보는 주소와 비밀값으로 로그인했습니다.",
            "An app signed in from a new address with a secret it had not used before.",
            "아는 서버인지 확인하고, 모르면 비밀값을 지우고 앱이 한 일을 확인하세요.",
            "Check that you know the server. If not, delete the secret and review what the app did.",
        ],
        "return_after_response" => [
            "대응한 뒤에도 공격자 방식의 로그인이 다시 성공했습니다.",
            "After the response, a sign-in in the attacker's way succeeded again.",
            "남은 세션, 앱 비밀값, 인증 수단, 등록된 기기를 모두 확인하고 다시 끊으세요.",
            "Check and remove remaining sessions, app secrets, sign-in methods and registered devices.",
        ],
        "admin_off_network" => [
            "회사 네트워크 밖에서 중요한 관리 작업을 했습니다.",
            "A sensitive administrative change was made from outside the company network.",
            "담당자가 직접 한 작업인지 확인하세요.",
            "Ask the administrator whether they made this change.",
        ],
        "persistence_after_signin" => [
            "의심스러운 로그인 뒤에 다시 들어올 수단을 남겼습니다.",
            "After a suspicious sign-in the account kept a way back in.",
            "추가된 인증 수단, 앱 비밀값, 계정, 기기를 지우고 세션을 끊으세요.",
            "Remove the added sign-in method, app secret, account or device, and end the sessions.",
        ],
        "early_risk_dismissal" => [
            "침해로 확정된 계정의 위험 표시를 암호 재설정 없이 해제했습니다.",
            "The risk of a compromised account was dismissed without a password reset.",
            "암호를 바꾸고 세션을 끊은 뒤에만 위험 표시를 해제하세요.",
            "Dismiss the risk only after the password was changed and the sessions were ended.",
        ],
        "contained_account_enabled" => [
            "공격 흔적 때문에 막은 계정을 암호 재설정 없이 다시 켰습니다.",
            "An account blocked after signs of an attack was switched on again without a new password.",
            "누가 왜 켰는지 확인하고, 암호와 인증 수단을 새로 정하기 전에는 다시 막으세요.",
            "Ask who switched it on and why. Block it again until the password and sign-in methods are new.",
        ],
        "owner_then_secret" => [
            "앱의 소유자가 된 계정이 곧이어 그 앱에 비밀값을 추가했습니다.",
            "An account became owner of an app and then added a secret to it.",
            "승인받은 작업인지 확인하고, 아니면 비밀값과 소유자를 지우세요.",
            "Check that this was approved. If not, remove the secret and the owner.",
        ],
        "domain_federation_change" => [
            "도메인의 로그인 방식이 바뀌었습니다. 새 설정을 가진 사람은 누구로든 로그인할 수 있습니다.",
            "How a domain signs in was changed. Whoever controls the new setting can sign in as anyone.",
            "승인받은 작업인지 바로 확인하고, 아니면 원래 설정으로 되돌리세요.",
            "Check at once that this was approved. If not, restore the earlier setting.",
        ],
        "auth_policy_change" => [
            "조직 전체의 로그인 정책이 바뀌었습니다.",
            "A tenant-wide sign-in policy was changed.",
            "약한 인증 방법을 켜거나 보호를 끈 것이 아닌지 확인하세요.",
            "Check that no weak method was switched on and no protection was switched off.",
        ],
        "mass_account_enable" => [
            "짧은 시간에 계정을 여러 개 켰습니다.",
            "Many accounts were switched on in a short time.",
            "승인받은 작업인지 확인하고, 사용하지 않는 계정은 다시 막으세요.",
            "Check that this was approved and block accounts that nobody uses.",
        ],
        "mfa_removal_burst" => [
            "짧은 시간에 여러 사용자의 인증 수단을 지웠습니다.",
            "The sign-in methods of many users were removed in a short time.",
            "승인받은 작업인지 확인하고, 해당 사용자가 직접 다시 등록하게 하세요.",
            "Check that this was approved and have the users register again themselves.",
        ],
        _ => [
            "짧게 쓰고 지웠거나 임시 이름을 단 앱 비밀값이 있습니다.",
            "An app secret was removed soon after it was added, or has a throwaway name.",
            "그 사이에 앱이 로그인하고 한 일을 확인하세요.",
            "Check what the app did while the secret was valid.",
        ],
    }
}

pub(super) fn signin_category_copy(category: &str, severity: &str) -> (String, String, String, String) {
    match category {
        "cross_tenant_ropc_bypass" => (
            String::from("교차 테넌트 리소스 대상으로 조건부 액세스 미평가(notApplied) 단일요소·ROPC 우회 로그인이 성공했습니다."),
            String::from("Single-factor or ROPC sign-in succeeded into a cross-tenant resource with Conditional Access notApplied."),
            String::from("세션 폐기·비밀번호 재설정 및 파트너 테넌트 인바운드/아웃바운드 교차 테넌트 MFA 정책을 즉시 강화하세요."),
            String::from("Revoke sessions, reset credentials, and enforce cross-tenant inbound/outbound Conditional Access MFA policies."),
        ),
        "sp_secret_replay" => (
            String::from("서비스 주체(SP) 시크릿 다중 IP 재생, 기준선+외부 동일 KeyId 재사용 또는 다수 SP 스윕이 감지되었습니다."),
            String::from("Service Principal secret multi-IP replay, baseline+external KeyId reuse, or cross-SP sweep was detected."),
            String::from("해당 앱의 클라이언트 시크릿을 즉시 폐기·교체하고 워크로드 ID 조건부 액세스(허용 IP)를 적용하세요."),
            String::from("Revoke and rotate the compromised client secret immediately and enforce Workload Identity Conditional Access IP controls."),
        ),
        "proxy_pool_takeover" => (
            String::from("단일 계정이 다수의 외부 프록시 풀 IP에서 스크립트 UA 또는 ROPC로 반복 로그인 성공했습니다."),
            String::from("Single account succeeded repeatedly across multiple external proxy-pool IPs via script UA or ROPC."),
            String::from("즉시 계정을 격리(온프레미스 AD 포함)하고 세션 토큰 폐기·비밀번호 변경·MFA 재등록을 수행하세요."),
            String::from("Isolate the account (including on-prem AD), revoke refresh tokens, reset passwords, and re-register MFA."),
        ),
        "device_code_flow" => (
            String::from("디바이스 코드 인증 흐름(deviceCodeFlow) 성공 또는 반복 시도가 감지되었습니다."),
            String::from("Device Code Flow authentication success or repeated probing was detected."),
            String::from("비인가 디바이스 코드 피싱 여부를 확인하고 조건부 액세스에서 디바이스 코드 흐름을 차단하세요."),
            String::from("Verify whether device code usage was authorized and block device code flow in Conditional Access."),
        ),
        "lockout_dos" => (
            String::from("분산 패스워드 스프레이로 인한 대규모 계정 잠금(AADSTS50053) 서비스 영향이 감지되었습니다."),
            String::from("Large-scale account lockout wave (AADSTS50053) from distributed password spraying was detected."),
            String::from("Entra Smart Lockout 임계치를 점검하고 공격 ASN/IP 대역 및 레거시 인증 경로를 차단하세요."),
            String::from("Review Entra Smart Lockout thresholds and block attacking IP/ASN ranges and legacy auth paths."),
        ),
        "mfa_bypass_suspect" => (
            String::from("MFA 요구 차단 직후 단일요소 우회 또는 3시간 내 타 국가·타 단말 로그인 성공이 감지되었습니다."),
            String::from("MFA challenge was followed by single-factor bypass or cross-country unmanaged device sign-in within 3h."),
            String::from("토큰·세션 탈취 여부를 즉시 조사하고 세션을 폐기한 뒤 피싱 방지 MFA(FIDO2)로 전환하세요."),
            String::from("Investigate token/session theft immediately, revoke sessions, and migrate to phishing-resistant MFA."),
        ),
        "script_ua_anomaly" => (
            String::from("사용자 계정 로그인에서 자동화 스크립트·CLI User-Agent가 감지되었습니다."),
            String::from("Automated script or CLI User-Agent was observed on a human sign-in."),
            String::from("승인된 자동화인지 확인하고 무단 스크립트 접근이라면 세션을 폐기하고 비밀번호를 교체하세요."),
            String::from("Verify whether script activity was authorized; if unauthorized, revoke sessions and rotate credentials."),
        ),
        "password_spray" => (
            if severity == "critical" {
                String::from("다수 계정 대상 패스워드 스프레이 이후 성공 로그인 정황이 감지되었습니다.")
            } else {
                String::from("동일 발신지 또는 계정 대상 반복 자격 증명 실패(패스워드 스프레이)가 감지되었습니다.")
            },
            if severity == "critical" {
                String::from("Password spray followed by a successful sign-in was detected.")
            } else {
                String::from("Repeated credential failures consistent with password spray were detected.")
            },
            String::from("대상 세션 토큰을 즉시 폐기하고 발신 IP 차단 및 스마트 잠금·조건부 액세스 정책을 점검하세요."),
            String::from("Revoke active sessions immediately, block the source IP range, and verify Smart Lockout and Conditional Access policies."),
        ),
        "impossible_travel" => (
            String::from("짧은 시간 내 지리적으로 불가능한 두 위치에서의 성공 로그인이 감지되었습니다."),
            String::from("Successful sign-ins from geographically impossible locations within a short interval were detected."),
            String::from("세션 리프레시 토큰을 폐기하고 최근 등록된 인증 수단 및 앱 동의 내역을 확인하세요."),
            String::from("Revoke refresh tokens and review recently registered authentication methods and OAuth consents."),
        ),
        "mfa_fatigue" => (
            String::from("반복적인 MFA 거부 이후 인증 시도(MFA 피로 공격) 패턴이 감지되었습니다."),
            String::from("Repeated MFA denials consistent with MFA fatigue prompting were detected."),
            String::from("계정 암호를 재설정하고 번호 일치(Number Matching) 및 피싱 방지 MFA(FIDO2) 적용을 확인하세요."),
            String::from("Reset the account password and verify Number Matching or phishing-resistant MFA enforcement."),
        ),
        "revoked_sp_secret" => (
            String::from("무효화되었거나 만료된 서비스 주체 클라이언트 시크릿·인증서 재사용 시도가 감지되었습니다."),
            String::from("Authentication attempts using an invalid or expired service principal secret or certificate were detected."),
            String::from("워크로드의 관리 ID 전환을 검토하고 잔존 만료 자격 증명 및 호출 워크로드를 정리하세요."),
            String::from("Migrate the workload to Managed Identity and purge stale client secrets from calling workloads."),
        ),
        "legacy_auth" => (
            String::from("MFA를 우회할 수 있는 레거시 인증 프로토콜(ROPC/IMAP/SMTP 등) 사용이 감지되었습니다."),
            String::from("Legacy authentication protocol usage that can bypass MFA was detected."),
            String::from("조건부 액세스에서 레거시 인증 차단을 강제하고 최신 OAuth2 클라이언트로 전환하세요."),
            String::from("Enforce Block Legacy Authentication in Conditional Access and migrate clients to modern OAuth2."),
        ),
        "ca_block_burst" => (
            String::from("조건부 액세스 정책에 의한 반복 차단 급증이 감지되었습니다."),
            String::from("A burst of Conditional Access policy blocks was detected."),
            String::from("차단된 로그인의 디바이스 준수 상태 및 자격 증명 탈취 여부를 점검하세요."),
            String::from("Verify device compliance posture and check whether credentials were compromised."),
        ),
        _ => (
            String::from("Entra ID 고위험 로그인 이상 징후가 감지되었습니다."),
            String::from("High-risk Entra ID sign-in anomaly was detected."),
            String::from("위험 로그인 상세 컨텍스트와 최근 활동 이력을 검토하고 필요 시 세션을 무효화하세요."),
            String::from("Review sign-in risk context and recent account activity, and revoke sessions if unauthorized."),
        ),
    }
}

fn parse_la_json_field(v: &Value) -> Option<Value> {
    match v {
        Value::Object(_) | Value::Array(_) => Some(v.clone()),
        Value::String(s) => {
            let t = s.trim();
            if (t.starts_with('{') && t.ends_with('}'))
                || (t.starts_with('[') && t.ends_with(']'))
            {
                serde_json::from_str::<Value>(t).ok()
            } else {
                None
            }
        }
        _ => None,
    }
}

fn audit_initiator_raw(row: &Value) -> (String, String) {
    let initiated_parsed = row
        .get("initiatedBy")
        .or_else(|| row.get("InitiatedBy"))
        .and_then(parse_la_json_field);
    let initiated = initiated_parsed.as_ref();
    let user = initiated.and_then(|v| v.get("user"));
    let app = initiated.and_then(|v| v.get("app"));

    let actor = user
        .and_then(|u| u.get("userPrincipalName").and_then(Value::as_str))
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            user.and_then(|u| u.get("id").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            app.and_then(|a| a.get("servicePrincipalId").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            app.and_then(|a| a.get("appId").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .or_else(|| {
            app.and_then(|a| a.get("displayName").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("")
        .to_string();

    let ip = user
        .and_then(|u| u.get("ipAddress").and_then(Value::as_str))
        .or_else(|| app.and_then(|a| a.get("ipAddress").and_then(Value::as_str)))
        .unwrap_or("")
        .to_string();

    (actor, ip)
}

fn audit_target_hint(row: &Value) -> (String, bool) {
    let mut target_id = String::new();
    let mut has_high_priv_role = false;

    let targets_parsed = row
        .get("targetResources")
        .or_else(|| row.get("TargetResources"))
        .and_then(parse_la_json_field);
    if let Some(targets) = targets_parsed.as_ref().and_then(Value::as_array) {
        for tgt in targets {
            let display = tgt
                .get("displayName")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let id = tgt.get("id").and_then(Value::as_str).unwrap_or_default();
            if target_id.is_empty() {
                if !id.trim().is_empty() {
                    target_id = id.trim().to_string();
                } else if !display.trim().is_empty() {
                    target_id = display.trim().to_string();
                }
            }
            let low = display.to_ascii_lowercase();
            if low.contains("global administrator")
                || low.contains("privileged role administrator")
                || low.contains("security administrator")
                || low.contains("application administrator")
                || low.contains("cloud application administrator")
                || low.contains("company administrator")
            {
                has_high_priv_role = true;
            }
            if let Some(props) = tgt.get("modifiedProperties").and_then(Value::as_array) {
                for prop in props {
                    let new_val = prop
                        .get("newValue")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    if new_val.contains("global administrator")
                        || new_val.contains("privileged role administrator")
                        || new_val.contains("company administrator")
                    {
                        has_high_priv_role = true;
                    }
                }
            }
        }
    }
    (target_id, has_high_priv_role)
}

pub(super) type AuditSpTrackingHit = (String, String, i64);

pub(super) fn classify_directory_audit_event(
    row: &Value,
    default_ts_ms: i64,
    key: &hmac::Key,
    idx: usize,
) -> Option<(NormalizedEntraSignal, Option<AuditSpTrackingHit>)> {
    let activity = row
        .get("activityDisplayName")
        .or_else(|| row.get("OperationName"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    if activity.is_empty() {
        return None;
    }
    let low = fdai_domain_core::subscription_security_shield::normalize_entra_operation_name(activity);
    // A new application without a key, a removed key, or a person who may open an application.
    if parse_m365_audit_record_from_json(row, default_ts_ms).adds_no_key()
        || fdai_domain_core::subscription_security_shield::is_app_role_for_people(activity)
    {
        return None;
    }
    let ts_ms = row
        .get("activityDateTime")
        .or_else(|| row.get("TimeGenerated"))
        .and_then(Value::as_str)
        .and_then(parse_iso8601_utc_ms)
        .unwrap_or(default_ts_ms);
    let (actor_raw, ip_raw) = audit_initiator_raw(row);
    let actor_hmac = pseudonymize_with_key(key, "actor", &actor_raw);
    let ip_hmac = pseudonymize_with_key(key, "ip", &ip_raw);
    let (target_raw, is_high_priv_role) = audit_target_hint(row);

    let (category, severity, mitre, summary_ko, summary_en, action_ko, action_en, sp_track) =
        if low.contains("add member to role")
            || low.contains("add eligible member to role")
            || low.contains("add scoped member to role")
            || low.contains("create role assignment")
        {
            let is_permanent_active = !low.contains("eligible")
                && (low.contains("permanent") || low == "add member to role");
            let sev = if is_high_priv_role || is_permanent_active {
                "critical"
            } else {
                "high"
            };
            (
                "privileged_role_change",
                sev,
                "T1098.003",
                if is_high_priv_role && is_permanent_active {
                    String::from("전역 관리자 또는 특권 역할에 PIM 영구(상시) 권한 부여가 감지되었습니다.")
                } else if is_high_priv_role {
                    String::from("전역 관리자 또는 특권 역할 관리자 권한 부여가 감지되었습니다.")
                } else if is_permanent_active {
                    String::from("Entra ID 디렉터리 역할에 영구(상시) 활성 권한 부여가 감지되었습니다.")
                } else {
                    String::from("Entra ID 디렉터리 역할 멤버 추가 변경이 감지되었습니다.")
                },
                if is_high_priv_role && is_permanent_active {
                    String::from("Permanent standing Global Administrator or privileged role assignment was detected.")
                } else if is_high_priv_role {
                    String::from("Global Administrator or Privileged Role Administrator assignment was detected.")
                } else if is_permanent_active {
                    String::from("Permanent standing Entra ID directory role assignment was detected.")
                } else {
                    String::from("Entra ID directory role member assignment was detected.")
                },
                String::from("PIM 승인 티켓 및 변경 창구 일치 여부를 즉시 검증하고 미승인 영구 할당을 적격(eligible)으로 전환·회수하세요."),
                String::from("Verify PIM approval ticket and change window immediately, and convert or revoke unauthorized permanent role grants."),
                None,
            )
        } else if low.contains("add service principal credentials")
            || low.contains("add application credentials")
            || low.contains("add service principal password")
            || low.contains("add key credential")
            || low.contains("certificates and secrets management")
            || low.contains("add owner to application")
            || low.contains("add owner to service principal")
            || low.contains("federated identity credential")
        {
            let app_pseudo = pseudonymize_app(
                key,
                if target_raw.is_empty() {
                    &actor_raw
                } else {
                    &target_raw
                },
            );
            (
                "app_credential_change",
                "high",
                "T1098.001",
                String::from("애플리케이션 또는 서비스 주체에 신규 시크릿·인증서·페더레이션 자격 증명 또는 소유자가 추가되었습니다."),
                String::from("A new secret, certificate, federated identity credential, or owner was added to an application or service principal."),
                String::from("신규 등록된 앱 자격 증명(OIDC 페더레이션 포함)의 승인 근거를 확인하고 미인가 시크릿은 즉시 폐기하세요."),
                String::from("Validate authorization for the newly added application credential (including OIDC federation) and revoke any unapproved credentials."),
                Some((app_pseudo, String::from("audit_credential_added"), ts_ms)),
            )
        } else if low.contains("conditional access policy")
            || low.contains("named location")
            || low.contains("cross-tenant")
            || low.contains("crosstenant")
            || low.contains("multitenantorg")
            || low.contains("multi-tenant organization")
            || low.contains("b2b direct")
            {
            let is_xtenant = low.contains("cross-tenant")
                || low.contains("crosstenant")
                || low.contains("multitenantorg")
                || low.contains("multi-tenant organization")
                || low.contains("b2b direct");
            let sev = if low.contains("delete") || is_xtenant {
                "critical"
            } else {
                "high"
            };
            let mitre = if is_xtenant {
                "T1199"
            } else {
                "T1562.001"
            };
            (
                "ca_policy_change",
                sev,
                mitre,
                if is_xtenant {
                    String::from("Entra ID 교차 테넌트(Cross-Tenant) 또는 MultiTenantOrg 설정 변경이 감지되었습니다.")
                } else if low.contains("named location") {
                    String::from("조건부 액세스 신뢰 위치(Named Location) 변경이 감지되었습니다.")
                } else if low.contains("delete") {
                    String::from("조건부 액세스(Conditional Access) 정책 삭제가 감지되었습니다.")
                } else {
                    String::from("조건부 액세스(Conditional Access) 정책 변경이 감지되었습니다.")
                },
                if is_xtenant {
                    String::from("Entra ID Cross-Tenant access or MultiTenantOrg configuration change was detected.")
                } else if low.contains("named location") {
                    String::from("Conditional Access Named Location modification was detected.")
                } else if low.contains("delete") {
                    String::from("Deletion of a Conditional Access policy was detected.")
                } else {
                    String::from("Modification of a Conditional Access policy was detected.")
                },
                String::from("제외 대상·신뢰 IP·교차 테넌트 MFA 신뢰·페더레이션 변경 여부를 즉시 비교 검토하고 기준 정책으로 복원하세요."),
                String::from("Diff the policy, trusted IP, cross-tenant MFA trust, or federation change for unauthorized exclusions and restore baseline."),
                None,
            )
        } else if low.contains("consent to application")
            || low.contains("add app role assignment")
            || low.contains("add oauth2permissiongrant")
            || low.contains("delegated permission grant")
        {
            (
                "consent_grant_change",
                "high",
                "T1550.001",
                String::from("OAuth 애플리케이션 권한 동의 또는 앱 역할 부여가 감지되었습니다."),
                String::from("OAuth application consent or app role assignment was granted."),
                String::from("부여된 Graph 권한 범위(Mail.Read, Directory.ReadWrite.All 등)를 점검하고 불필요한 동의를 철회하세요."),
                String::from("Inspect granted Graph scopes (e.g. Mail.Read, Directory.ReadWrite.All) and revoke unapproved consents."),
                None,
            )
        } else if low.contains("security info")
            || low.contains("authentication method")
            || low.contains("delete platform credential")
            || low.contains("delete passwordless")
            || low.contains("strongauthentication")
            || low.contains("reset user password")
        {
            // One change is daily work of a user or the help desk. Many of them, or one after a
            // suspicious sign-in, are findings of their own.
            let sev = "medium";
            (
                "mfa_auth_method_change",
                sev,
                "T1098.005",
                String::from("사용자 MFA 또는 인증 수단(플랫폼·패스워드리스 자격 증명 포함) 등록·변경·삭제가 감지되었습니다."),
                String::from("User MFA or authentication method (including platform/passwordless credential) mutation was detected."),
                String::from("본인 또는 승인된 헬프데스크 요청 여부를 확인하고 미인가 인증 수단을 제거하세요."),
                String::from("Confirm whether the change was user-initiated or ticketed, and remove unauthorized authentication methods."),
                None,
            )
        } else if low == "confirmaccountcompromised"
            || low.contains("confirm user compromised")
        {
            (
                "account_compromised_confirmed",
                "critical",
                "T1078.004",
                String::from("Identity Protection 침해 확정(ConfirmAccountCompromised) 이벤트가 감지되었습니다."),
                String::from("Identity Protection account compromise confirmation (ConfirmAccountCompromised) event was detected."),
                String::from("대상 계정의 세션 폐기·비밀번호 재설정·MFA 재등록 및 온프레미스 AD 격리 완료 여부를 즉시 검증하세요."),
                String::from("Verify session revocation, password reset, MFA re-registration, and on-premises AD isolation for the confirmed compromised account."),
                None,
            )
        } else if low == "dismissuser"
            || low.contains("dismiss user")
            || low.contains("confirm user safe")
        {
            (
                "risk_dismissal",
                "medium",
                "T1562.001",
                String::from("Identity Protection 위험 사용자 해제(DismissUser) 이벤트가 감지되었습니다."),
                String::from("Identity Protection risky-user dismissal (DismissUser) event was detected."),
                String::from("침해 확정 계정이 성급히 해제되지 않았는지 수행 주체(앱·관리자)와 비밀번호·세션 조치 완료 여부를 검증하세요."),
                String::from("Verify the initiating app/admin and confirm no compromised account was prematurely dismissed before password/session remediation."),
                None,
            )
        } else {
            return None;
        };

    let signal = NormalizedEntraSignal {
        signal_id: format!("entra-audit-{category}-{actor_hmac}-{ts_ms}-{idx}"),
        timestamp_ms: ts_ms,
        timestamp_utc: unix_ms_to_utc_rfc3339(ts_ms),
        plane: "entra_audit",
        category,
        severity,
        mitre_technique: mitre,
        actor_hmac,
        ip_hmac,
        summary_ko,
        summary_en,
        recommended_action_ko: action_ko,
        recommended_action_en: action_en,
    };

    Some((signal, sp_track))
}
