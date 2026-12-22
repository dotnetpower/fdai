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
                "critical",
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
            || (low.contains("domain") && low.contains("federat"))
        {
            let is_domain_fed = low.contains("domain") && low.contains("federat");
            let is_xtenant = low.contains("cross-tenant")
                || low.contains("crosstenant")
                || low.contains("multitenantorg")
                || low.contains("multi-tenant organization")
                || low.contains("b2b direct");
            let sev = if low.contains("delete") || is_domain_fed || is_xtenant {
                "critical"
            } else {
                "high"
            };
            let mitre = if is_domain_fed {
                "T1484.002"
            } else if is_xtenant {
                "T1199"
            } else {
                "T1562.001"
            };
            (
                "ca_policy_change",
                sev,
                mitre,
                if is_domain_fed {
                    String::from("Entra ID 도메인 페더레이션 설정 변경(Golden SAML 위험)이 감지되었습니다.")
                } else if is_xtenant {
                    String::from("Entra ID 교차 테넌트(Cross-Tenant) 또는 MultiTenantOrg 설정 변경이 감지되었습니다.")
                } else if low.contains("named location") {
                    String::from("조건부 액세스 신뢰 위치(Named Location) 변경이 감지되었습니다.")
                } else if low.contains("delete") {
                    String::from("조건부 액세스(Conditional Access) 정책 삭제가 감지되었습니다.")
                } else {
                    String::from("조건부 액세스(Conditional Access) 정책 변경이 감지되었습니다.")
                },
                if is_domain_fed {
                    String::from("Entra ID domain federation settings modification (Golden SAML risk) was detected.")
                } else if is_xtenant {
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
            let sev = if low.contains("admin") || low.contains("delete") {
                "high"
            } else {
                "medium"
            };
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
                "high",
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
