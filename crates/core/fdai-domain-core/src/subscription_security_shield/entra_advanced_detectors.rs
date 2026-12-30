// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust, Zero-I/O Advanced Entra ID Behavioral Threat Detectors (SRP submodule).
//!
//! Complements `entra_signin_detector` with high-precision cross-event behavioral rules:
//! 1. Delayed MFA-block (`50076`/`50079`) -> ROPC / single-factor bypass (up to 24h) & 1st-party public client ROPC
//! 2. MFA-less 3rd-party AI application entry (`singleFactorAuthentication` on AI app surfaces)
//! 3. Same-IP batch re-login bursts (excluding managed corporate NAT proxies)
//! 4. Parallel-client same-second bursts (`>= 2` distinct clients within 1,000 ms for one actor)
//! 5. Service Principal secret bundle replay (rapid multi-IP SP sign-ins) & revoked-secret retries (`7000215`)
//! 6. Script/CLI User-Agent anomalies on human interactive sign-ins (excluding benign connectors/SDKs)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};

use super::entra_signin_detector::{
    classify_entra_error_code, EntraSignInDetectionSummary, EntraSignInErrorClass,
    EntraSignInRecord, NAT_PROXY_MIN_SUCCESS_USERS,
};

pub const MFA_TO_ROPC_BYPASS_WINDOW_MS: i64 = 24 * 3_600 * 1_000;
pub const MFA_CROSS_COUNTRY_WINDOW_MS: i64 = 3 * 3_600 * 1_000;
pub const BATCH_RELOGIN_WINDOW_MS: i64 = 5 * 60 * 1_000;
pub const BATCH_RELOGIN_MIN_USERS: usize = 3;
pub const PARALLEL_CLIENT_WINDOW_MS: i64 = 1_000;
pub const SP_MULTI_IP_REPLAY_WINDOW_MS: i64 = 60 * 1_000;
pub const SP_MULTI_IP_REPLAY_MIN_IPS: usize = 3;
pub const SP_CROSS_SWEEP_WINDOW_MS: i64 = 60 * 1_000;
pub const SP_CROSS_SWEEP_MIN_APPS: usize = 3;
pub const SP_BASELINE_MIN_DAYS: usize = 3;
pub const PROXY_POOL_TAKEOVER_MIN_IPS: usize = 3;
pub const LOCKOUT_DOS_MIN_USERS: usize = 10;
pub const LOCKOUT_DOS_MIN_EVENTS: usize = 25;
pub const REVOKED_SECRET_RETRY_WINDOW_MS: i64 = 10 * 60 * 1_000;
pub const DISTRIBUTED_SPRAY_WINDOW_MS: i64 = 60 * 60 * 1_000;
pub const DISTRIBUTED_SPRAY_MIN_IPS: usize = 4;
pub const DISTRIBUTED_SPRAY_MIN_USERS: usize = 6;
pub const DISTRIBUTED_SPRAY_ANY_CLIENT_MIN_IPS: usize = 10;
pub const DISTRIBUTED_SPRAY_ANY_CLIENT_MIN_USERS: usize = 20;

fn has_ascii_word_token(hay: &str, token: &str) -> bool {
    let bytes = hay.as_bytes();
    let tlen = token.len();
    if tlen == 0 || bytes.len() < tlen {
        return false;
    }
    let mut start = 0_usize;
    while let Some(rel) = hay[start..].find(token) {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after_idx = idx + tlen;
        let after_ok = after_idx == bytes.len() || !bytes[after_idx].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

#[must_use]
pub fn is_ropc_protocol(rec: &EntraSignInRecord) -> bool {
    let proto = rec.authentication_protocol.trim().to_ascii_lowercase();
    let client = rec.client_app_used.trim().to_ascii_lowercase();
    proto == "ropc"
        || proto.contains("ropc")
        || proto.contains("resourceownerpassword")
        || proto.contains("resource_owner_password")
        || proto.contains("resource-owner-password")
        || client.contains("ropc")
        || client.contains("resource owner password")
        || client.contains("resource_owner_password")
}

#[must_use]
pub fn is_first_party_public_client(rec: &EntraSignInRecord) -> bool {
    let app_id = rec.app_id.trim().to_ascii_lowercase();
    let app_name = rec.app_display_name.trim().to_ascii_lowercase();
    matches!(
        app_id.as_str(),
        "04b07795-8ddb-461a-bbee-02f9e1bf7b46"
            | "1950a258-227b-4e31-a9cf-717495945fc2"
            | "14d82eec-204b-4c2f-b7e8-296a70dab67e"
            | "d3590ed6-52b3-4102-aeff-aad2292ab01c"
            | "1b730954-1685-4b74-9bfd-dac224a7b894"
            | "c44b4083-3bb0-49c1-b47d-974e53cbdf3c"
    ) || app_name.contains("azure cli")
        || app_name.contains("azure powershell")
        || app_name.contains("azure active directory powershell")
        || app_name.contains("graph command line")
        || app_name.contains("azure portal")
}

#[must_use]
pub fn is_device_code_protocol(rec: &EntraSignInRecord) -> bool {
    let proto = rec.authentication_protocol.trim().to_ascii_lowercase();
    let client = rec.client_app_used.trim().to_ascii_lowercase();
    proto.contains("devicecode")
        || proto.contains("device_code")
        || proto.contains("device-code")
        || client.contains("devicecode")
        || client.contains("device code")
}

#[must_use]
pub fn is_cross_tenant_signin(rec: &EntraSignInRecord) -> bool {
    let home = rec.home_tenant_id.trim();
    let res = rec.resource_tenant_id.trim();
    if !home.is_empty() && !res.is_empty() && !home.eq_ignore_ascii_case(res) {
        return true;
    }
    let xtype = rec.cross_tenant_access_type.trim().to_ascii_lowercase();
    !xtype.is_empty() && xtype != "none" && xtype != "unknownfuturevalue"
}

/// Entra Connect signs in with a password every few minutes to synchronise the directory.
#[must_use]
pub fn is_directory_sync_signin(rec: &EntraSignInRecord) -> bool {
    let user = rec.user_principal_name.trim().to_ascii_lowercase();
    let app = rec.app_display_name.trim().to_ascii_lowercase();
    let res = rec.resource_display_name.trim().to_ascii_lowercase();
    user.starts_with("sync_")
        && (app.contains("active directory connect") || app.contains("entra connect") || app.contains("directory sync"))
        && (res.is_empty() || res.contains("windows azure active directory") || res.contains("sync"))
        && attack_ua_family(rec).is_none_or(|f| f == "EMPTY_1P")
}

#[must_use]
pub fn is_ca_not_applied(rec: &EntraSignInRecord) -> bool {
    let ca = rec.conditional_access_status.trim().to_ascii_lowercase();
    ca == "notapplied"
        || ca == "not_applied"
        || ca == "not applied"
        || (ca.is_empty() && rec.applied_ca_policies_count == Some(0))
}

#[must_use]
pub fn is_sensitive_sp_resource(rec: &EntraSignInRecord) -> bool {
    let res = rec.resource_display_name.trim().to_ascii_lowercase();
    if res.is_empty() {
        return false;
    }
    const SENSITIVE_RESOURCES: [&str; 13] = [
        "azure resource manager",
        "management.azure.com",
        "key vault",
        "vault.azure.net",
        "microsoft graph",
        "graph.microsoft.com",
        "azure storage",
        "cognitive services",
        "cognitiveservices.azure.com",
        "azure sql",
        "machine learning",
        "exchange online",
        "sharepoint online",
    ];
    SENSITIVE_RESOURCES.iter().any(|tok| res.contains(tok))
}

/// Detects bare `"Mozilla/5.0"`, truncated/stub Mozilla UAs, tool placeholder `<RndUA>`,
/// or empty UA specifically on 1st-party CLI/Portal/PowerShell or ROPC sign-ins.
#[must_use]
pub fn is_stub_or_empty_attack_ua(rec: &EntraSignInRecord) -> bool {
    let low = rec.user_agent.trim().to_ascii_lowercase();
    if low == "<rndua>" || low.contains("<rndua>") {
        return true;
    }
    let high_value_client = is_first_party_public_client(rec) || is_ropc_protocol(rec);
    if !high_value_client {
        return false;
    }
    if low.is_empty() {
        return true;
    }
    if low == "mozilla/5.0" {
        return true;
    }
    low.starts_with("mozilla/5.0 (")
        && low.len() < 42
        && !low.contains("applewebkit")
        && !low.contains("gecko")
}

/// Classifies an automated/spoofed attack User-Agent into a canonical campaign family.
/// Azure CLI and Azure PowerShell name the HTTP library they were built on, as a script of an attacker would.
/// A person who signed in with more than a password uses them as intended.
fn is_azure_command_line(rec: &EntraSignInRecord) -> bool {
    const AZURE_CLI: &str = "04b07795-8ddb-461a-bbee-02f9e1bf7b46";
    const AZURE_POWERSHELL: &str = "1950a258-227b-4e31-a9cf-717495945fc2";
    [AZURE_CLI, AZURE_POWERSHELL].iter().any(|id| rec.app_id.trim().eq_ignore_ascii_case(id))
        && rec.authentication_requirement.trim().eq_ignore_ascii_case("multiFactorAuthentication")
        && !is_ropc_protocol(rec)
        && !is_device_code_protocol(rec)
}

/// A workload identity federation sign-in: the application has no secret that someone could copy, and build
/// machines get another address each time.
fn has_no_secret(key_id: &str) -> bool {
    !key_id.is_empty() && key_id.bytes().all(|b| matches!(b, b'0' | b'-'))
}

#[must_use]
pub fn attack_ua_family(rec: &EntraSignInRecord) -> Option<&'static str> {
    let low = rec.user_agent.trim().to_ascii_lowercase();
    if low.contains("python-requests") {
        if is_script_tool_user_agent(&rec.user_agent) {
            return Some("PYREQ");
        }
        return None;
    }
    if low.contains("python-urllib") {
        if is_script_tool_user_agent(&rec.user_agent) {
            return Some("URLLIB");
        }
        return None;
    }
    if low.contains("curl/") {
        return Some("CURL");
    }
    if low.contains("go-http-client") {
        return Some("GO");
    }
    if low.contains("powershell/") {
        return Some("PSH");
    }
    if is_script_tool_user_agent(&rec.user_agent) {
        return Some("SCRIPT");
    }
    if low.contains("<rndua>") {
        return Some("RND_UA");
    }
    if is_stub_or_empty_attack_ua(rec) {
        if low.is_empty() {
            return Some("EMPTY_1P");
        }
        if low == "mozilla/5.0" {
            return Some("BARE_MOZ");
        }
        return Some("MOZ_SHORT");
    }
    None
}

#[must_use]
pub fn is_ai_application_surface(rec: &EntraSignInRecord) -> bool {
    let hay = format!(
        "{} {}",
        rec.app_display_name.trim().to_ascii_lowercase(),
        rec.resource_display_name.trim().to_ascii_lowercase()
    );
    const AI_APP_SUBSTRINGS: [&str; 10] = [
        "openai",
        "cognitive services",
        "ai foundry",
        "azure ai",
        "chatgpt",
        "claude",
        "anthropic",
        "perplexity",
        "copilot studio",
        "huggingface",
    ];
    if AI_APP_SUBSTRINGS.iter().any(|tok| hay.contains(tok)) {
        return true;
    }
    if has_ascii_word_token(&hay, "llm") {
        return true;
    }
    if has_ascii_word_token(&hay, "cursor") {
        const DB_CURSOR_CONTEXT: [&str; 8] = [
            "database", "sql", "oracle", "postgres", "mysql", "redis", "jdbc", "odbc",
        ];
        if !DB_CURSOR_CONTEXT.iter().any(|db| has_ascii_word_token(&hay, db)) {
            return true;
        }
    }
    false
}

#[must_use]
pub fn is_single_factor_auth(rec: &EntraSignInRecord) -> bool {
    let req = rec.authentication_requirement.trim().to_ascii_lowercase();
    req == "singlefactorauthentication" || req == "single-factor" || req == "singlefactor"
}

#[must_use]
pub fn is_script_tool_user_agent(ua: &str) -> bool {
    let low = ua.trim().to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    // High-confidence CLI / non-browser HTTP clients cannot be exempted by appending spoofed
    // browser/app tokens like `Mozilla/5.0` or `Office`.
    const HARD_SCRIPT_UAS: [&str; 6] = [
        "curl/",
        "wget/",
        "go-http-client",
        "libwww-perl",
        "httpie/",
        "powershell/",
    ];
    if HARD_SCRIPT_UAS.iter().any(|s| low.contains(s)) {
        return true;
    }
    const PYTHON_HTTP_UAS: [&str; 4] = [
        "python-requests",
        "python-urllib",
        "aiohttp",
        "httpx/",
    ];
    if PYTHON_HTTP_UAS.iter().any(|s| low.contains(s)) {
        // Only official Microsoft / Azure SDK wrappers legitimately embed Python HTTP clients.
        const OFFICIAL_SDK_WRAPPERS: [&str; 4] = [
            "azure-sdk",
            "microsoft-graph",
            "msgraph-sdk",
            "msal",
        ];
        return !OFFICIAL_SDK_WRAPPERS.iter().any(|sdk| low.contains(sdk));
    }
    false
}

#[must_use]
pub fn is_cognitive_services_audience(rec: &EntraSignInRecord) -> bool {
    let res = rec.resource_display_name.trim().to_ascii_lowercase();
    res.contains("cognitive services")
        || res.contains("cognitiveservices.azure.com")
        || res.contains("azure openai")
        || res.contains("ai foundry")
}

/// Evaluates advanced behavioral threat rules over normalized Entra ID Sign-in records.
#[must_use]
pub fn evaluate_entra_advanced_signals(
    records: &[EntraSignInRecord],
    default_ts_ms: i64,
    summary: &mut EntraSignInDetectionSummary,
) -> Vec<SecurityActivitySignal> {
    let mut signals: Vec<SecurityActivitySignal> = Vec::new();
    let mut mfa_blocks_by_user: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    let mut ropc_success_by_user: BTreeMap<String, Vec<(i64, String, bool)>> = BTreeMap::new();
    let mut single_factor_success_by_user: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    let mut ip_success_events: BTreeMap<String, Vec<(i64, String, bool)>> = BTreeMap::new();
    let mut user_client_events: BTreeMap<String, Vec<(i64, String, String, bool)>> = BTreeMap::new();
    let mut sp_revoked_failures: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();
    let mut sp_success_ips: BTreeMap<String, Vec<(i64, String)>> = BTreeMap::new();

    let mut dedup_mfa_less_ai: BTreeSet<(String, String)> = BTreeSet::new();
    let mut dedup_script_ua: BTreeSet<(String, String)> = BTreeSet::new();
    let mut dedup_cog_token: BTreeSet<(String, String)> = BTreeSet::new();
    let mut dedup_xtenant_ropc: BTreeSet<(String, String)> = BTreeSet::new();
    let mut dedup_device_code: BTreeSet<(String, bool)> = BTreeSet::new();
    let mut dedup_sp_script: BTreeSet<(String, String)> = BTreeSet::new();
    let mut device_code_fail_counts: BTreeMap<String, (usize, i64)> = BTreeMap::new();
    let mut mfa_geo_challenges_by_user: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    struct HumanGeoSuccess {
        ts: i64,
        country: String,
        device_id: String,
        ip: String,
        managed: bool,
    }
    struct SpScriptCandidate {
        ts: i64,
        sp_actor: String,
        ip: String,
        resource: String,
        key_id: String,
        fam: &'static str,
        succeeded: bool,
    }
    let mut human_geo_success_by_user: BTreeMap<String, Vec<HumanGeoSuccess>> = BTreeMap::new();
    let mut proxy_pool_success_by_user: BTreeMap<String, Vec<(i64, String, String)>> = BTreeMap::new();
    let mut sp_ip_days: BTreeMap<(String, String), BTreeSet<i64>> = BTreeMap::new();
    let mut sp_ip_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut sp_ip_last: BTreeMap<(String, String), i64> = BTreeMap::new();
    let mut sp_key_success_ips: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut sp_sweep_events: BTreeMap<&'static str, Vec<(i64, String, String)>> = BTreeMap::new();
    let mut sp_script_ip_apps: BTreeMap<String, (BTreeSet<String>, i64)> = BTreeMap::new();
    let mut sp_script_candidates: Vec<SpScriptCandidate> = Vec::new();
    let mut home_tenant_blocks_by_user: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    let mut valid_pwd_spray_hits_by_user: BTreeMap<String, (BTreeSet<String>, usize, i64)> =
        BTreeMap::new();
    let mut lockout_50053_events: Vec<(i64, &str, &str)> = Vec::new();

    // Pre-pass: identify verified corporate NAT egress proxies (>= NAT_PROXY_MIN_SUCCESS_USERS)
    let mut success_users_by_ip: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for rec in records {
        if rec.error_code == Some(0) {
            let ip = rec.ip_address.trim();
            let user = rec.user_principal_name.trim();
            if !ip.is_empty() && !user.is_empty() && user.contains('@') {
                success_users_by_ip.entry(ip).or_default().insert(user);
            }
        }
    }
    let nat_proxy_ips: BTreeSet<&str> = success_users_by_ip
        .into_iter()
        .filter(|(_, users)| users.len() >= NAT_PROXY_MIN_SUCCESS_USERS)
        .map(|(ip, _)| ip)
        .collect();

    // Rows arrive newest first, so the blocks of the home tenant are collected before anything reads them.
    for rec in records {
        let blocked = matches!(
            rec.error_code.map(classify_entra_error_code),
            Some(EntraSignInErrorClass::MfaChallengeRequired | EntraSignInErrorClass::ConditionalAccessBlocked)
        );
        if blocked && !is_cross_tenant_signin(rec) && !rec.user_principal_name.trim().is_empty() {
            home_tenant_blocks_by_user
                .entry(rec.user_principal_name.trim().to_ascii_lowercase())
                .or_default()
                .push(if rec.timestamp_ms > 0 { rec.timestamp_ms } else { default_ts_ms });
        }
    }

    for (idx, rec) in records.iter().enumerate() {
        let ts = if rec.timestamp_ms > 0 {
            rec.timestamp_ms
        } else {
            default_ts_ms
        };
        let user_key = rec.user_principal_name.trim().to_ascii_lowercase();
        let ip_key = rec.ip_address.trim().to_string();
        let app_key = if !rec.app_id.trim().is_empty() {
            rec.app_id.trim().to_ascii_lowercase()
        } else {
            rec.app_display_name.trim().to_ascii_lowercase()
        };
        let actor_label = if !user_key.is_empty() {
            user_key.as_str()
        } else if !app_key.is_empty() {
            app_key.as_str()
        } else if !ip_key.is_empty() {
            ip_key.as_str()
        } else {
            "unknown-entra-actor"
        };

        let err_class = match rec.error_code {
            Some(code) => classify_entra_error_code(code),
            None if rec.explicit_failure => EntraSignInErrorClass::CredentialOrLockout,
            None => EntraSignInErrorClass::OtherFailure,
        };
        let is_success = err_class == EntraSignInErrorClass::Success;
        let is_human_upn = user_key.contains('@');
        let is_nat_ip = !ip_key.is_empty() && nat_proxy_ips.contains(ip_key.as_str());
        let ua_family = attack_ua_family(rec);
        // The record of a person names the application that the person used as well.
        let is_sp_row = !is_human_upn
            || !rec.sp_credential_key_id.trim().is_empty()
            || matches!(
                err_class,
                EntraSignInErrorClass::InvalidClientSecret
                    | EntraSignInErrorClass::ExpiredClientSecret
                    | EntraSignInErrorClass::InvalidClientCertificate
                    | EntraSignInErrorClass::UnregisteredAppOrSp
            );
        if is_sp_row && !ip_key.is_empty() {
            let sp_actor = if !rec.service_principal_id.trim().is_empty() {
                rec.service_principal_id.trim().to_ascii_lowercase()
            } else if !app_key.is_empty() {
                app_key.clone()
            } else {
                actor_label.to_string()
            };
            let day_bucket = ts.div_euclid(86_400_000);
            sp_ip_days
                .entry((sp_actor.clone(), ip_key.clone()))
                .or_default()
                .insert(day_bucket);
            *sp_ip_counts.entry((sp_actor.clone(), ip_key.clone())).or_insert(0) += 1;
            let last = sp_ip_last.entry((sp_actor.clone(), ip_key.clone())).or_insert(ts);
            *last = (*last).max(ts);
            if is_success && !rec.sp_credential_key_id.trim().is_empty() {
                sp_key_success_ips
                    .entry((sp_actor.clone(), rec.sp_credential_key_id.trim().to_ascii_lowercase()))
                    .or_default()
                    .insert(ip_key.clone());
            }
            if let Some(fam) = ua_family {
                if !is_nat_ip {
                    sp_sweep_events
                        .entry(fam)
                        .or_default()
                        .push((ts, sp_actor.clone(), ip_key.clone()));
                    let ip_apps = sp_script_ip_apps
                        .entry(ip_key.clone())
                        .or_insert_with(|| (BTreeSet::new(), ts));
                    ip_apps.0.insert(sp_actor.clone());
                    ip_apps.1 = ip_apps.1.max(ts);
                    let secret_err = matches!(
                        err_class,
                        EntraSignInErrorClass::InvalidClientSecret
                            | EntraSignInErrorClass::ExpiredClientSecret
                    );
                    if secret_err || (is_success && is_sensitive_sp_resource(rec)) || fam == "CURL"
                    {
                        sp_script_candidates.push(SpScriptCandidate {
                            ts,
                            sp_actor,
                            ip: ip_key.clone(),
                            resource: rec.resource_display_name.clone(),
                            key_id: rec.sp_credential_key_id.clone(),
                            fam,
                            succeeded: is_success,
                        });
                    }
                }
            }
        }
        if is_human_upn && rec.error_code == Some(50053) && !ip_key.is_empty() && !is_nat_ip {
            lockout_50053_events.push((ts, rec.user_principal_name.trim(), rec.ip_address.trim()));
        }
        if is_human_upn
            && !is_nat_ip
            && ua_family.is_some()
            && matches!(
                err_class,
                EntraSignInErrorClass::MfaChallengeRequired
                    | EntraSignInErrorClass::ConditionalAccessBlocked
                    | EntraSignInErrorClass::MfaDenied
            )
        {
            let e = valid_pwd_spray_hits_by_user
                .entry(user_key.clone())
                .or_insert_with(|| (BTreeSet::new(), 0, ts));
            if !ip_key.is_empty() {
                e.0.insert(ip_key.clone());
            }
            e.1 += 1;
            e.2 = e.2.max(ts);
        }

        match err_class {
            EntraSignInErrorClass::MfaChallengeRequired => {
                if !user_key.is_empty() {
                    mfa_blocks_by_user.entry(user_key.clone()).or_default().push((ts, ip_key.clone()));
                    if !rec.country_or_region.trim().is_empty() {
                        mfa_geo_challenges_by_user
                            .entry(user_key.clone())
                            .or_default()
                            .push((
                                ts,
                                rec.country_or_region.trim().to_ascii_uppercase(),
                                rec.device_id.trim().to_ascii_lowercase(),
                            ));
                    }
                }
            }
            EntraSignInErrorClass::InvalidClientSecret => {
                let sp_actor = if !app_key.is_empty() {
                    app_key.clone()
                } else {
                    actor_label.to_string()
                };
                sp_revoked_failures
                    .entry(sp_actor)
                    .or_default()
                    .push((ts, ip_key.clone()));
            }
            EntraSignInErrorClass::Success => {
                if !user_key.is_empty() && is_ropc_protocol(rec) && !is_directory_sync_signin(rec) {
                    ropc_success_by_user.entry(user_key.clone()).or_default().push((
                        ts,
                        rec.app_display_name.clone(),
                        is_first_party_public_client(rec),
                    ));
                }
                let on_managed_device = rec.is_managed == Some(true) || rec.is_compliant == Some(true);
                if !user_key.is_empty() && is_single_factor_auth(rec) && !on_managed_device {
                    single_factor_success_by_user
                        .entry(user_key.clone())
                        .or_default()
                        .push((ts, rec.app_display_name.clone(), ip_key.clone()));
                }
                if !ip_key.is_empty() && is_human_upn {
                    let managed = rec.is_managed == Some(true) || rec.is_compliant == Some(true);
                    ip_success_events
                        .entry(ip_key.clone())
                        .or_default()
                        .push((ts, user_key.clone(), managed));
                    if !rec.country_or_region.trim().is_empty() {
                        human_geo_success_by_user
                            .entry(user_key.clone())
                            .or_default()
                            .push(HumanGeoSuccess {
                                ts,
                                country: rec.country_or_region.trim().to_ascii_uppercase(),
                                device_id: rec.device_id.trim().to_ascii_lowercase(),
                                ip: ip_key.clone(),
                                managed,
                            });
                    }
                    if !is_nat_ip && (ua_family.is_some() || is_ropc_protocol(rec)) && !is_directory_sync_signin(rec) {
                        proxy_pool_success_by_user
                            .entry(user_key.clone())
                            .or_default()
                            .push((
                                ts,
                                ip_key.clone(),
                                rec.country_or_region.trim().to_ascii_uppercase(),
                            ));
                    }
                }
                if is_human_upn {
                    let client_tag = if !rec.app_display_name.trim().is_empty() {
                        rec.app_display_name.trim().to_ascii_lowercase()
                    } else {
                        rec.client_app_used.trim().to_ascii_lowercase()
                    };
                    let by_tool = is_ropc_protocol(rec)
                        || ua_family.is_some()
                        || client_tag.contains("cli")
                        || client_tag.contains("powershell");
                    if !client_tag.is_empty() {
                        user_client_events
                            .entry(user_key.clone())
                            .or_default()
                            .push((ts, client_tag, ip_key.clone(), by_tool));
                    }
                }
                if !is_human_upn && !ip_key.is_empty() {
                    let sp_actor = if !app_key.is_empty() {
                        app_key.clone()
                    } else {
                        actor_label.to_string()
                    };
                    sp_success_ips
                        .entry(sp_actor)
                        .or_default()
                        .push((ts, ip_key.clone()));
                }
            }
            _ => {}
        }

        // Rule 2: MFA-less 3P AI app entry point
        if is_success
            && is_human_upn
            && is_ai_application_surface(rec)
            && is_single_factor_auth(rec)
            && dedup_mfa_less_ai.insert((user_key.clone(), app_key.clone()))
        {
            summary.mfa_less_ai_app_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-mfaless-ai-app-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: user_key.clone(),
                target_node_id: format!(
                    "entra:ai-app:{}",
                    if rec.app_display_name.is_empty() {
                        app_key.as_str()
                    } else {
                        rec.app_display_name.as_str()
                    }
                ),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 560,
                detail: format!(
                    "MFA-less single-factor sign-in into AI application `{}` from ip `{}` (ca={})",
                    rec.app_display_name, ip_key, rec.conditional_access_status
                ),
            });
        }

        // Cognitive Services / Azure OpenAI audience token acquisition from script/ROPC/SP context
        if is_success
            && is_cognitive_services_audience(rec)
            && is_human_upn
            && !is_azure_command_line(rec)
            && (is_script_tool_user_agent(&rec.user_agent) || is_ropc_protocol(rec))
            && dedup_cog_token.insert((actor_label.to_string(), ip_key.clone()))
        {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-cog-token-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: actor_label.to_string(),
                target_node_id: String::from("azure:cognitive-services:token-audience"),
                kind: ActivitySignalKind::AiEndpointUsageSpike,
                anomaly_score_x100: 510,
                detail: format!(
                    "Cognitive Services / AI audience token issued to `{actor_label}` from ip `{ip_key}` (resource=`{}`, proto=`{}`)",
                    rec.resource_display_name, rec.authentication_protocol
                ),
            });
        }

        // Rule 1b: Cross-Tenant ROPC / Single-Factor sign-in with Conditional Access `notApplied`
        if is_success
            && is_human_upn
            && is_cross_tenant_signin(rec)
            && is_ca_not_applied(rec)
            // A guest who opens a partner site in the browser signs in with one factor there too.
            && (is_ropc_protocol(rec) || (is_single_factor_auth(rec) && ua_family.is_some()))
            && dedup_xtenant_ropc.insert((
                user_key.clone(),
                rec.resource_tenant_id.trim().to_ascii_lowercase(),
            ))
        {
            summary.cross_tenant_ropc_bypasses += 1;
            let has_home_block = home_tenant_blocks_by_user
                .get(&user_key)
                .is_some_and(|bs| bs.iter().any(|&b| (0..=MFA_TO_ROPC_BYPASS_WINDOW_MS).contains(&(ts - b))));
            let score = if has_home_block || ua_family.is_some() { 695 } else { 650 };
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-xtenant-ropc-bypass-{user_key}-{ts}"),
                event_time_ms: ts,
                actor_id: user_key.clone(),
                target_node_id: format!("entra:resource-tenant:{}", rec.resource_tenant_id),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: score,
                detail: format!(
                    "CRITICAL CROSS-TENANT ROPC/CA BYPASS: `{user_key}` succeeded single-factor/ROPC into cross-tenant resource `{}` (resource_tenant=`{}`, ca=`{}`, ua_family={:?}, prior_home_mfa_block={has_home_block})",
                    rec.resource_display_name, rec.resource_tenant_id, rec.conditional_access_status, ua_family
                ),
            });
        }

        // Rule 6b: Device Code Flow authentication (`deviceCode` / `deviceCodeFlow`)
        if is_device_code_protocol(rec) {
            if is_success {
                if dedup_device_code.insert((actor_label.to_string(), true)) {
                    summary.device_code_flow_events += 1;
                    signals.push(SecurityActivitySignal {
                        signal_id: format!("entra-device-code-{idx}-{ts}"),
                        event_time_ms: ts,
                        actor_id: actor_label.to_string(),
                        target_node_id: String::from("entra:device-code-flow"),
                        kind: ActivitySignalKind::RbacEscalation,
                        anomaly_score_x100: 600,
                        detail: format!(
                            "Entra Device Code Flow sign-in SUCCEEDED for `{actor_label}` from ip `{ip_key}` (proto=`{}`, app=`{}`)",
                            rec.authentication_protocol, rec.app_display_name
                        ),
                    });
                }
            } else {
                let entry = device_code_fail_counts
                    .entry(actor_label.to_string())
                    .or_insert((0, ts));
                entry.0 += 1;
                entry.1 = entry.1.max(ts);
            }
        }

        // Rule 6: Script/CLI User-Agent anomaly on human sign-in (success or MFA challenge)
        if is_human_upn
            && (is_success || err_class == EntraSignInErrorClass::MfaChallengeRequired)
            && is_script_tool_user_agent(&rec.user_agent)
            && !is_azure_command_line(rec)
            && dedup_script_ua.insert((user_key.clone(), rec.user_agent.to_ascii_lowercase()))
        {
            summary.script_ua_anomalies += 1;
            let score = if is_success { 575 } else { 470 };
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-script-ua-{idx}-{ts}"),
                event_time_ms: ts,
                actor_id: user_key.clone(),
                target_node_id: String::from("entra:tenant"),
                kind: if is_success {
                    ActivitySignalKind::StealthPersistenceMutated
                } else {
                    ActivitySignalKind::DeniedProbeAttempt
                },
                anomaly_score_x100: score,
                detail: format!(
                    "Automated/script User-Agent `{}` used for human sign-in (ip=`{}`, err_class={:?})",
                    rec.user_agent, ip_key, err_class
                ),
            });
        }
    }

    // Rule 1: MFA challenge (50076/50079) followed by delayed ROPC or single-factor bypass within 24h
    for (user, ropc_hits) in &ropc_success_by_user {
        let mfa_blocks = mfa_blocks_by_user.get(user);
        let mut escalated_bypass = false;
        let mut latest_ts = 0_i64;
        let mut first_party_used = false;
        let mut matched_app = String::new();

        for (r_ts, app_name, is_1p) in ropc_hits {
            latest_ts = latest_ts.max(*r_ts);
            first_party_used |= *is_1p;
            if matched_app.is_empty() {
                matched_app = app_name.clone();
            }
            if let Some(blocks) = mfa_blocks {
                if blocks
                    .iter()
                    .any(|(b_ts, _)| *r_ts >= *b_ts && (*r_ts - *b_ts) <= MFA_TO_ROPC_BYPASS_WINDOW_MS)
                {
                    escalated_bypass = true;
                }
            }
        }

        summary.ropc_bypass_events += 1;
        let (score, detail) = if escalated_bypass {
            (
                685_u32,
                format!(
                    "CRITICAL MFA-TO-ROPC BYPASS: account `{user}` hit 50076/50079 MFA block then succeeded via ROPC within 24h (app=`{matched_app}`, first_party_public_client={first_party_used})"
                ),
            )
        } else if first_party_used {
            (
                590_u32,
                format!(
                    "1st-party public client ROPC authentication succeeded for `{user}` (app=`{matched_app}`) bypassing interactive MFA"
                ),
            )
        } else {
            (
                530_u32,
                format!(
                    "Legacy ROPC authentication succeeded for `{user}` (app=`{matched_app}`)"
                ),
            )
        };
        signals.push(SecurityActivitySignal {
            signal_id: format!("entra-ropc-bypass-{user}-{latest_ts}"),
            event_time_ms: latest_ts,
            actor_id: user.clone(),
            target_node_id: String::from("entra:conditional-access:ropc"),
            kind: ActivitySignalKind::RbacEscalation,
            anomaly_score_x100: score,
            detail,
        });
    }

    for (user, blocks) in &mfa_blocks_by_user {
        if ropc_success_by_user.contains_key(user) {
            continue;
        }
        if let Some(sf_hits) = single_factor_success_by_user.get(user) {
            // After a passed MFA prompt the same place signs in with one factor all day long.
            if let Some((sf_ts, app_name, _)) = sf_hits.iter().find(|(sf_ts, _, sf_ip)| {
                blocks.iter().any(|(b_ts, b_ip)| {
                    *sf_ts > *b_ts
                        && (*sf_ts - *b_ts) <= MFA_TO_ROPC_BYPASS_WINDOW_MS
                        && (b_ip != sf_ip || b_ip.is_empty())
                })
            }) {
                summary.ropc_bypass_events += 1;
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-mfa-block-then-sf-{user}-{sf_ts}"),
                    event_time_ms: *sf_ts,
                    actor_id: user.clone(),
                    target_node_id: String::from("entra:conditional-access:mfa"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 635,
                    detail: format!(
                        "MFA-blocked account (`50076`/`50079`) subsequently succeeded with single-factor auth within 24h (app=`{app_name}`)"
                    ),
                });
            }
        }
    }

    // Rule 3: Same-IP batch re-login burst (excluding managed corporate NAT proxies)
    for (ip, evs) in &ip_success_events {
        let distinct_all: BTreeSet<&str> = evs.iter().map(|(_, u, _)| u.as_str()).collect();
        if distinct_all.len() < BATCH_RELOGIN_MIN_USERS
            || distinct_all.len() >= NAT_PROXY_MIN_SUCCESS_USERS
        {
            continue;
        }
        let managed_count = evs.iter().filter(|(_, _, m)| *m).count();
        if managed_count * 2 >= evs.len() {
            continue;
        }
        let mut sorted: Vec<(i64, &str)> = evs.iter().map(|(t, u, _)| (*t, u.as_str())).collect();
        sorted.sort_by_key(|(t, _)| *t);

        let mut best_distinct = 0_usize;
        let mut best_ts = 0_i64;
        let mut left = 0_usize;
        for right in 0..sorted.len() {
            while sorted[right].0.saturating_sub(sorted[left].0) > BATCH_RELOGIN_WINDOW_MS {
                left += 1;
            }
            let win_users: BTreeSet<&str> = sorted[left..=right].iter().map(|(_, u)| *u).collect();
            if win_users.len() > best_distinct {
                best_distinct = win_users.len();
                best_ts = sorted[right].0;
            }
        }
        if best_distinct >= BATCH_RELOGIN_MIN_USERS {
            summary.batch_relogin_ips += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-batch-relogin-{ip}-{best_ts}"),
                event_time_ms: best_ts,
                actor_id: format!("ip:{ip}"),
                target_node_id: String::from("entra:tenant"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 565,
                detail: format!(
                    "Same-IP batch re-login burst: {best_distinct} distinct unmanaged accounts succeeded from ip `{ip}` within 5m"
                ),
            });
        }
    }

    // Rule 4: Parallel-client same-second burst (same human user, >=2 distinct clients within 1s)
    for (user, evs) in &user_client_events {
        if evs.len() < 2 {
            continue;
        }
        let mut sorted: Vec<(i64, &str, &str, bool)> =
            evs.iter().map(|(t, c, ip, tool)| (*t, c.as_str(), ip.as_str(), *tool)).collect();
        sorted.sort_by_key(|(t, ..)| *t);
        let mut detected: Option<(i64, String, String)> = None;
        for i in 0..sorted.len() {
            for j in (i + 1)..sorted.len() {
                if sorted[j].0.saturating_sub(sorted[i].0) > PARALLEL_CLIENT_WINDOW_MS {
                    break;
                }
                // Two office apps opening together at one place are a normal start of the day.
                if sorted[i].1 != sorted[j].1
                    && (sorted[i].2 != sorted[j].2 || sorted[i].3 || sorted[j].3)
                {
                    detected = Some((
                        sorted[j].0,
                        sorted[i].1.to_string(),
                        sorted[j].1.to_string(),
                    ));
                    break;
                }
            }
            if detected.is_some() {
                break;
            }
        }
        if let Some((ts, c1, c2)) = detected {
            summary.parallel_client_bursts += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-parallel-client-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("entra:tenant"),
                kind: ActivitySignalKind::StealthPersistenceMutated,
                anomaly_score_x100: 540,
                detail: format!(
                    "Parallel-client same-second sign-in burst for `{user}` across `{c1}` and `{c2}` within <=1s"
                ),
            });
        }
    }

    // Rule 5a: Revoked / invalid SP client secret retries (7000215)
    for (sp_actor, fails) in &sp_revoked_failures {
        let mut sorted = fails.clone();
        sorted.sort_by_key(|(t, _)| *t);
        let distinct_ips: BTreeSet<&str> = sorted
            .iter()
            .map(|(_, ip)| ip.as_str())
            .filter(|ip| !ip.is_empty())
            .collect();
        let last_ts = sorted.last().map_or(default_ts_ms, |(t, _)| *t);
        let within_win = sorted
            .first()
            .is_some_and(|(first_t, _)| last_ts.saturating_sub(*first_t) <= REVOKED_SECRET_RETRY_WINDOW_MS);
        if distinct_ips.len() >= 2 || (sorted.len() >= 3 && within_win) {
            summary.sp_secret_replay_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-sp-revoked-secret-{sp_actor}-{last_ts}"),
                event_time_ms: last_ts,
                actor_id: sp_actor.clone(),
                target_node_id: format!("entra:service-principal:{sp_actor}"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: if distinct_ips.len() >= 2 { 615 } else { 520 },
                detail: format!(
                    "Revoked/invalid Service Principal secret retry (`7000215`): {} failures across {} distinct IPs for `{sp_actor}`",
                    sorted.len(),
                    distinct_ips.len().max(1)
                ),
            });
        }
    }

    // Rule 5b: Rapid multi-IP Service Principal secret bundle replay (>=3 distinct IPs within 60s)
    for (sp_actor, evs) in &sp_success_ips {
        let mut sorted = evs.clone();
        sorted.sort_by_key(|(t, _)| *t);
        let mut best_ips = 0_usize;
        let mut best_ts = 0_i64;
        let mut left = 0_usize;
        for right in 0..sorted.len() {
            while sorted[right].0.saturating_sub(sorted[left].0) > SP_MULTI_IP_REPLAY_WINDOW_MS {
                left += 1;
            }
            let win_ips: BTreeSet<&str> = sorted[left..=right]
                .iter()
                .map(|(_, ip)| ip.as_str())
                .collect();
            if win_ips.len() > best_ips {
                best_ips = win_ips.len();
                best_ts = sorted[right].0;
            }
        }
        if best_ips >= SP_MULTI_IP_REPLAY_MIN_IPS {
            summary.sp_secret_replay_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-sp-multi-ip-replay-{sp_actor}-{best_ts}"),
                event_time_ms: best_ts,
                actor_id: sp_actor.clone(),
                target_node_id: format!("entra:service-principal:{sp_actor}"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 660,
                detail: format!(
                    "Service Principal secret bundle replay: `{sp_actor}` authenticated from {best_ips} distinct IPs within 60s"
                ),
            });
        }
    }

    // Rule 6b (failed bursts): repeated Device Code Flow attempts (>=3)
    for (actor, (cnt, last_ts)) in &device_code_fail_counts {
        if *cnt >= 3 && dedup_device_code.insert((actor.clone(), false)) {
            summary.device_code_flow_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-device-code-burst-{actor}-{last_ts}"),
                event_time_ms: *last_ts,
                actor_id: actor.clone(),
                target_node_id: String::from("entra:device-code-flow"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 485,
                detail: format!(
                    "Repeated Entra Device Code Flow attempts ({cnt} blocked/failed) for `{actor}`"
                ),
            });
        }
    }

    // Rule 5c: Service Principal Same-KeyId Reuse across Baseline (>=3d) and Non-Baseline External IPs
    for ((sp_actor, key_id), ips) in &sp_key_success_ips {
        if ips.len() < 2 {
            continue;
        }
        let mut baseline_ips = Vec::new();
        let mut novel_external_ips = Vec::new();
        for ip in ips {
            let days = sp_ip_days
                .get(&(sp_actor.clone(), ip.clone()))
                .map_or(0, BTreeSet::len);
            if days >= SP_BASELINE_MIN_DAYS || nat_proxy_ips.contains(ip.as_str()) {
                baseline_ips.push(ip.as_str());
            } else {
                novel_external_ips.push(ip.as_str());
            }
        }
        let last_of = |ip: &str| sp_ip_last.get(&(sp_actor.clone(), ip.to_string())).copied().unwrap_or(default_ts_ms);
        let ev_ts = novel_external_ips.iter().map(|ip| last_of(ip)).max().unwrap_or(default_ts_ms);
        // An application that changed its address on earlier days as well does so by design.
        let rotating = novel_external_ips.iter().filter(|ip| ev_ts - last_of(ip) > 86_400_000).count() >= 3;
        if !baseline_ips.is_empty() && !novel_external_ips.is_empty() && !rotating {
            summary.sp_key_reuse_compromises += 1;
            summary.sp_secret_replay_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-sp-key-reuse-{sp_actor}-{key_id}-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: sp_actor.clone(),
                target_node_id: format!("entra:service-principal:{sp_actor}"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 690,
                detail: format!(
                    "CONFIRMED SP SECRET REUSE: `{sp_actor}` key_id=`{key_id}` succeeded from both baseline IP(s) ({}) and {} novel external IP(s)",
                    baseline_ips.len(),
                    novel_external_ips.len()
                ),
            });
        }
    }

    // Rule 5d: Low-rate SP Anomalous Script Access (R2/R4: non-baseline IP + script UA + sensitive resource/secret error)
    for cand in &sp_script_candidates {
        let SpScriptCandidate {
            ts,
            sp_actor,
            ip,
            resource,
            key_id,
            fam,
            succeeded,
        } = cand;
        let days = sp_ip_days
            .get(&(sp_actor.clone(), ip.clone()))
            .map_or(0, BTreeSet::len);
        let hits = sp_ip_counts
            .get(&(sp_actor.clone(), ip.clone()))
            .copied()
            .unwrap_or(0);
        if days >= SP_BASELINE_MIN_DAYS || (*succeeded && has_no_secret(key_id)) {
            continue;
        }
        if (*fam == "CURL" || hits <= 3) && dedup_sp_script.insert((sp_actor.clone(), ip.clone())) {
            summary.sp_anomalous_script_events += 1;
            let score = if *succeeded { 635 } else { 545 };
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-sp-script-access-{sp_actor}-{ts}"),
                event_time_ms: *ts,
                actor_id: sp_actor.clone(),
                target_node_id: format!("entra:service-principal:{sp_actor}"),
                kind: if *succeeded {
                    ActivitySignalKind::AnomalousOutboundExfiltration
                } else {
                    ActivitySignalKind::DeniedProbeAttempt
                },
                anomaly_score_x100: score,
                detail: format!(
                    "Anomalous SP script access ({fam}, R2/R4): `{sp_actor}` from non-baseline ip `{ip}` (hits={hits}, resource=`{resource}`, key_id=`{key_id}`, succeeded={succeeded})"
                ),
            });
        }
    }

    // Rule 5e: Cross-SP 60s Sweep (R3: same script UA targeting >=3 distinct SPs within 60s)
    for (fam, evs) in &mut sp_sweep_events {
        if evs.len() < SP_CROSS_SWEEP_MIN_APPS {
            continue;
        }
        evs.sort_by_key(|(t, _, _)| *t);
        let mut best: Option<(usize, usize, i64)> = None;
        let mut left = 0_usize;
        for right in 0..evs.len() {
            while evs[right].0.saturating_sub(evs[left].0) > SP_CROSS_SWEEP_WINDOW_MS {
                left += 1;
            }
            let apps: BTreeSet<&str> = evs[left..=right].iter().map(|(_, sp, _)| sp.as_str()).collect();
            let ips: BTreeSet<&str> = evs[left..=right].iter().map(|(_, _, ip)| ip.as_str()).collect();
            if apps.len() >= SP_CROSS_SWEEP_MIN_APPS {
                let cand = (apps.len(), ips.len(), evs[right].0);
                if best.is_none_or(|b| cand.0 > b.0) {
                    best = Some(cand);
                }
            }
        }
        if let Some((app_cnt, ip_cnt, ev_ts)) = best {
            summary.sp_cross_sweep_events += 1;
            summary.sp_secret_replay_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-sp-cross-sweep-{fam}-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: format!("sp-sweep:{fam}"),
                target_node_id: String::from("entra:service-principals"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 670,
                detail: format!(
                    "Cross-SP secret replay sweep (R3): UA `{fam}` targeted {app_cnt} distinct Service Principals across {ip_cnt} non-NAT IP(s) within 60s"
                ),
            });
        }
    }

    // Rule 5f: Non-baseline external IP accessing >=2 distinct SPs with script UA (R5)
    for (ip, (apps, last_ts)) in &sp_script_ip_apps {
        if apps.len() < 2 {
            continue;
        }
        let non_baseline_apps = apps
            .iter()
            .filter(|sp| {
                sp_ip_days
                    .get(&((*sp).clone(), ip.clone()))
                    .map_or(0, BTreeSet::len)
                    < SP_BASELINE_MIN_DAYS
            })
            .count();
        if non_baseline_apps >= 2 {
            summary.sp_anomalous_script_events += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-sp-multi-app-ip-{ip}-{last_ts}"),
                event_time_ms: *last_ts,
                actor_id: format!("ip:{ip}"),
                target_node_id: String::from("entra:service-principals"),
                kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                anomaly_score_x100: 615,
                detail: format!(
                    "Non-baseline external IP `{ip}` accessed {non_baseline_apps} distinct Service Principals with script UA (R5)"
                ),
            });
        }
    }

    // Rule 8: Single-account residential proxy pool takeover (>=3 distinct non-NAT IPs with script UA or ROPC)
    for (user, all) in &proxy_pool_success_by_user {
        let newest = all.iter().map(|(t, _, _)| *t).max().unwrap_or(default_ts_ms);
        let evs: Vec<&(i64, String, String)> =
            all.iter().filter(|(t, _, _)| newest - *t <= MFA_TO_ROPC_BYPASS_WINDOW_MS).collect();
        let ips: BTreeSet<&str> = evs.iter().map(|(_, ip, _)| ip.as_str()).collect();
        if ips.len() >= PROXY_POOL_TAKEOVER_MIN_IPS {
            let countries: BTreeSet<&str> = evs
                .iter()
                .map(|(_, _, c)| c.as_str())
                .filter(|c| !c.is_empty())
                .collect();
            let last_ts = evs.iter().map(|(t, _, _)| *t).max().unwrap_or(default_ts_ms);
            summary.proxy_pool_takeovers += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-proxy-pool-takeover-{user}-{last_ts}"),
                event_time_ms: last_ts,
                actor_id: user.clone(),
                target_node_id: String::from("entra:tenant"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: if countries.len() >= 2 { 685 } else { 660 },
                detail: format!(
                    "Residential proxy-pool account takeover: `{user}` succeeded {} times via script/ROPC across {} distinct external IPs ({} countries)",
                    evs.len(),
                    ips.len(),
                    countries.len().max(1)
                ),
            });
        }
    }

    // Rule 9: MFA challenge followed within 3h by cross-country & cross-device sign-in success
    for (user, challenges) in &mfa_geo_challenges_by_user {
        let Some(successes) = human_geo_success_by_user.get(user) else {
            continue;
        };
        let mut matched: Option<(i64, &str, &str, &str)> = None;
        for (c_ts, c_country, c_dev) in challenges {
            for succ in successes {
                let dt = succ.ts - *c_ts;
                if (0..=MFA_CROSS_COUNTRY_WINDOW_MS).contains(&dt)
                    && *c_country != succ.country
                    && !succ.managed
                    && (c_dev.is_empty() || succ.device_id.is_empty() || *c_dev != succ.device_id)
                {
                    matched = Some((
                        succ.ts,
                        c_country.as_str(),
                        succ.country.as_str(),
                        succ.ip.as_str(),
                    ));
                    break;
                }
            }
            if matched.is_some() {
                break;
            }
        }
        if let Some((ev_ts, c1, c2, s_ip)) = matched {
            summary.mfa_cross_country_jumps += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-mfa-xcountry-jump-{user}-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: user.clone(),
                target_node_id: String::from("entra:conditional-access:mfa"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: 610,
                detail: format!(
                    "MFA bypass suspect: `{user}` hit MFA challenge in `{c1}` then succeeded within 3h from different country `{c2}` unmanaged device (ip=`{s_ip}`)"
                ),
            });
        }
    }

    // Rule 7: Distributed / IP-rotated password spray wave (botnet / residential proxy spray),
    // excluding verified corporate NAT egress proxies (>= NAT_PROXY_MIN_SUCCESS_USERS distinct successful users).
    // People who mistype their password and then get in from the same place are not part of a wave.
    let mut ok_pairs: BTreeMap<(String, &str), i64> = BTreeMap::new();
    for rec in records.iter().filter(|r| r.error_code == Some(0)) {
        let last = ok_pairs
            .entry((rec.user_principal_name.trim().to_ascii_lowercase(), rec.ip_address.trim()))
            .or_insert(rec.timestamp_ms);
        *last = (*last).max(rec.timestamp_ms);
    }
    let mut cred_fail_events: Vec<(i64, &str, &str, bool)> = Vec::new();
    for rec in records {
        if rec.error_code.map(classify_entra_error_code)
            == Some(EntraSignInErrorClass::CredentialOrLockout)
        {
            let user = rec.user_principal_name.trim();
            let ip = rec.ip_address.trim();
            let ts = if rec.timestamp_ms > 0 { rec.timestamp_ms } else { default_ts_ms };
            let got_in = ok_pairs.get(&(user.to_ascii_lowercase(), ip)).is_some_and(|ok| *ok >= ts);
            if !user.is_empty() && !ip.is_empty() && !nat_proxy_ips.contains(ip) && !got_in {
                let by_tool = rec.user_agent.trim().is_empty() || attack_ua_family(rec).is_some();
                cred_fail_events.push((ts, user, ip, by_tool));
            }
        }
    }
    if cred_fail_events.len() >= DISTRIBUTED_SPRAY_MIN_USERS {
        cred_fail_events.sort_by_key(|(ts, ..)| *ts);
        let mut best_window: Option<(usize, usize, i64, usize)> = None;
        let mut left = 0_usize;
        let mut ips: BTreeMap<&str, usize> = BTreeMap::new();
        let mut users: BTreeMap<&str, usize> = BTreeMap::new();
        let mut tools = 0_usize;
        for right in 0..cred_fail_events.len() {
            let (ts, user, ip, by_tool) = cred_fail_events[right];
            *users.entry(user).or_insert(0) += 1;
            *ips.entry(ip).or_insert(0) += 1;
            tools += usize::from(by_tool);
            while ts.saturating_sub(cred_fail_events[left].0) > DISTRIBUTED_SPRAY_WINDOW_MS {
                let (_, old_user, old_ip, old_tool) = cred_fail_events[left];
                for (map, key) in [(&mut users, old_user), (&mut ips, old_ip)] {
                    if let Some(n) = map.get_mut(key) {
                        *n -= 1;
                        if *n == 0 {
                            map.remove(key);
                        }
                    }
                }
                tools -= usize::from(old_tool);
                left += 1;
            }
            let total = right - left + 1;
            // A few browsers with wrong passwords are everyday life; many at once, or a tool, are not.
            let enough = (ips.len() >= DISTRIBUTED_SPRAY_MIN_IPS
                && users.len() >= DISTRIBUTED_SPRAY_MIN_USERS
                && tools * 2 >= total)
                || (ips.len() >= DISTRIBUTED_SPRAY_ANY_CLIENT_MIN_IPS
                    && users.len() >= DISTRIBUTED_SPRAY_ANY_CLIENT_MIN_USERS);
            if enough {
                let cand = (users.len(), ips.len(), ts, total);
                if best_window.is_none_or(|prev| cand.0 > prev.0 || (cand.0 == prev.0 && cand.1 > prev.1)) {
                    best_window = Some(cand);
                }
            }
        }
        if let Some((u_cnt, ip_cnt, ev_ts, total_fails)) = best_window {
            summary.distributed_spray_waves += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-distributed-spray-wave-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: format!("distributed-spray:{ip_cnt}-ips"),
                target_node_id: String::from("entra:tenant"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 685,
                detail: format!(
                    "Distributed IP-rotated password spray wave: {total_fails} credential failures across {ip_cnt} distinct IPs targeting {u_cnt} distinct users within 60m"
                ),
            });
        }
    }

    // Rule 7b: Valid-password MFA/CA hits from script/attack UA (T3/T4 credential leak during distributed spray)
    for (user, (ips, count, last_ts)) in &valid_pwd_spray_hits_by_user {
        if *count >= 2 || ips.len() >= 2 {
            let tier = if *count >= 2 && ips.len() >= 2 { "T3" } else { "T4" };
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-distributed-spray-valid-pwd-{user}-{last_ts}"),
                event_time_ms: *last_ts,
                actor_id: user.clone(),
                target_node_id: String::from("entra:tenant"),
                kind: ActivitySignalKind::RbacEscalation,
                anomaly_score_x100: if tier == "T3" { 620 } else { 555 },
                detail: format!(
                    "Password-match ({tier}) under script/attack UA paused at MFA/CA: `{user}` hit {count} valid-password MFA/CA blocks across {} distinct non-NAT IP(s)",
                    ips.len().max(1)
                ),
            });
        }
    }

    // Rule 7c: Smart Lockout (50053) DoS wave (normal user availability impact)
    if lockout_50053_events.len() >= LOCKOUT_DOS_MIN_USERS {
        lockout_50053_events.sort_by_key(|(ts, _, _)| *ts);
        let mut best_lockout: Option<(usize, usize, usize, i64)> = None;
        let mut left = 0_usize;
        for right in 0..lockout_50053_events.len() {
            while lockout_50053_events[right]
                .0
                .saturating_sub(lockout_50053_events[left].0)
                > DISTRIBUTED_SPRAY_WINDOW_MS
            {
                left += 1;
            }
            let slice = &lockout_50053_events[left..=right];
            let users: BTreeSet<&str> = slice.iter().map(|(_, u, _)| *u).collect();
            let ips: BTreeSet<&str> = slice.iter().map(|(_, _, ip)| *ip).collect();
            if users.len() >= LOCKOUT_DOS_MIN_USERS || slice.len() >= LOCKOUT_DOS_MIN_EVENTS {
                let cand = (users.len(), slice.len(), ips.len(), lockout_50053_events[right].0);
                if best_lockout.is_none_or(|b| cand.0 > b.0 || (cand.0 == b.0 && cand.1 > b.1)) {
                    best_lockout = Some(cand);
                }
            }
        }
        if let Some((u_cnt, ev_cnt, ip_cnt, ev_ts)) = best_lockout {
            summary.lockout_dos_waves += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-lockout-dos-{ev_ts}"),
                event_time_ms: ev_ts,
                actor_id: format!("lockout-dos:{u_cnt}-users"),
                target_node_id: String::from("entra:smart-lockout"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 640,
                detail: format!(
                    "Entra Account Lockout DoS wave (AADSTS50053): {ev_cnt} lockouts affecting {u_cnt} distinct users from {ip_cnt} non-NAT IPs within 60m"
                ),
            });
        }
    }

    signals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription_security_shield::entra_signin_detector::evaluate_entra_signin_records;

    #[test]
    fn detects_delayed_mfa_50076_to_ropc_bypass_over_seven_hours_later() {
        let base = 1_760_000_000_000_i64;
        let seven_h_45m = (7 * 3600 + 45 * 60) * 1_000_i64;
        let records = vec![
            EntraSignInRecord {
                timestamp_ms: base,
                user_principal_name: String::from("user1@example.invalid"),
                ip_address: String::from("198.51.100.21"),
                error_code: Some(50076),
                user_agent: String::from("python-requests/2.31.0"),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + seven_h_45m,
                user_principal_name: String::from("user1@example.invalid"),
                ip_address: String::from("198.51.100.22"),
                error_code: Some(0),
                authentication_protocol: String::from("ropc"),
                authentication_requirement: String::from("singleFactorAuthentication"),
                app_id: String::from("04b07795-8ddb-461a-bbee-02f9e1bf7b46"),
                app_display_name: String::from("Microsoft Azure CLI"),
                ..EntraSignInRecord::default()
            },
        ];
        let report = evaluate_entra_signin_records(&records, base);
        assert_eq!(report.summary.mfa_challenge_required_count, 1);
        assert_eq!(report.summary.benign_noise_suppressed, 0);
        assert_eq!(report.summary.ropc_bypass_events, 1);
        assert_eq!(report.summary.script_ua_anomalies, 1);
        assert!(report
            .signals
            .iter()
            .any(|s| s.detail.contains("CRITICAL MFA-TO-ROPC BYPASS") && s.anomaly_score_x100 >= 680));
    }

    #[test]
    fn detects_sp_secret_multi_ip_replay_and_7000215_revoked_retries() {
        let base = 1_760_100_000_000_i64;
        let records = vec![
            EntraSignInRecord {
                timestamp_ms: base,
                app_id: String::from("sp-synthetic-01"),
                ip_address: String::from("198.51.100.31"),
                error_code: Some(0),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 4_000,
                app_id: String::from("sp-synthetic-01"),
                ip_address: String::from("198.51.100.32"),
                error_code: Some(0),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 11_000,
                app_id: String::from("sp-synthetic-01"),
                ip_address: String::from("198.51.100.33"),
                error_code: Some(0),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 20_000,
                app_id: String::from("sp-synthetic-01"),
                ip_address: String::from("198.51.100.34"),
                error_code: Some(7000215),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 25_000,
                app_id: String::from("sp-synthetic-01"),
                ip_address: String::from("198.51.100.35"),
                error_code: Some(7000215),
                ..EntraSignInRecord::default()
            },
        ];
        let report = evaluate_entra_signin_records(&records, base);
        assert_eq!(report.summary.invalid_client_secret_count, 2);
        assert_eq!(report.summary.sp_secret_replay_events, 2);
        assert!(report
            .signals
            .iter()
            .any(|s| s.detail.contains("secret bundle replay")));
        assert!(report
            .signals
            .iter()
            .any(|s| s.detail.contains("7000215")));
    }

    #[test]
    fn detects_parallel_clients_batch_relogin_and_mfaless_ai_app_without_fp_on_benign_ua() {
        let base = 1_760_200_000_000_i64;
        let records = vec![
            EntraSignInRecord {
                timestamp_ms: base,
                user_principal_name: String::from("alice@example.invalid"),
                ip_address: String::from("198.51.100.40"),
                error_code: Some(0),
                app_display_name: String::from("Azure AI Foundry Portal"),
                authentication_requirement: String::from("singleFactorAuthentication"),
                user_agent: String::from("Mozilla/5.0"),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 500,
                user_principal_name: String::from("alice@example.invalid"),
                ip_address: String::from("198.51.100.40"),
                error_code: Some(0),
                app_display_name: String::from("Azure CLI"),
                user_agent: String::from("azure-sdk-python/1.0"),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 10_000,
                user_principal_name: String::from("bob@example.invalid"),
                ip_address: String::from("198.51.100.40"),
                error_code: Some(0),
                app_display_name: String::from("Portal"),
                ..EntraSignInRecord::default()
            },
            EntraSignInRecord {
                timestamp_ms: base + 20_000,
                user_principal_name: String::from("carol@example.invalid"),
                ip_address: String::from("198.51.100.40"),
                error_code: Some(0),
                app_display_name: String::from("Portal"),
                ..EntraSignInRecord::default()
            },
        ];
        let report = evaluate_entra_signin_records(&records, base);
        assert_eq!(report.summary.mfa_less_ai_app_events, 1);
        assert_eq!(report.summary.parallel_client_bursts, 1);
        assert_eq!(report.summary.batch_relogin_ips, 1);
        assert_eq!(report.summary.script_ua_anomalies, 0);
    }

    #[test]
    fn detects_distributed_ip_rotated_password_spray_below_single_ip_threshold() {
        let base = 1_760_000_000_000_i64;
        let records: Vec<EntraSignInRecord> = (0..6)
            .map(|i| EntraSignInRecord {
                timestamp_ms: base + i * 30_000,
                user_principal_name: format!("user{i}@contoso.example"),
                ip_address: format!("198.51.100.{}", 10 + i),
                error_code: Some(50126),
                app_display_name: String::from("Microsoft Office 365"),
                ..EntraSignInRecord::default()
            })
            .collect();
        let report = evaluate_entra_signin_records(&records, base);
        assert_eq!(report.summary.distributed_spray_waves, 1);
        assert!(
            report
                .signals
                .iter()
                .any(|s| s.signal_id.starts_with("entra-distributed-spray-wave-")),
            "expected distributed spray wave signal even when per-IP count is 1"
        );
    }

    #[test]
    fn suppresses_distributed_spray_false_positive_from_corporate_nat_proxies() {
        let base = 1_760_000_000_000_i64;
        let mut records: Vec<EntraSignInRecord> = Vec::new();
        for ip_idx in 0..4 {
            let ip = format!("203.0.113.{}", 200 + ip_idx);
            // Corporate NAT egress: >= NAT_PROXY_MIN_SUCCESS_USERS distinct successful users
            for u in 0..NAT_PROXY_MIN_SUCCESS_USERS {
                records.push(EntraSignInRecord {
                    timestamp_ms: base + (u as i64) * 1_000,
                    user_principal_name: format!("emp_{ip_idx}_{u}@contoso.example"),
                    ip_address: ip.clone(),
                    error_code: Some(0),
                    app_display_name: String::from("Microsoft Office 365"),
                    ..EntraSignInRecord::default()
                });
            }
            // Normal password typos from same corporate NAT IPs
            for t in 0..2 {
                records.push(EntraSignInRecord {
                    timestamp_ms: base + 60_000 + (t as i64) * 1_000,
                    user_principal_name: format!("typo_{ip_idx}_{t}@contoso.example"),
                    ip_address: ip.clone(),
                    error_code: Some(50126),
                    app_display_name: String::from("Microsoft Office 365"),
                    ..EntraSignInRecord::default()
                });
            }
        }
        let report = evaluate_entra_signin_records(&records, base);
        assert_eq!(report.summary.distributed_spray_waves, 0);
    }

    #[test]
    fn round4_script_ua_spoofing_ai_surface_boundaries_and_ropc_variants() {
        // Spoofing Mozilla/Office inside script UAs must NOT bypass script UA detection.
        assert!(is_script_tool_user_agent("python-requests/2.31.0 (Mozilla/5.0 compatible)"));
        assert!(is_script_tool_user_agent("curl/8.5.0 office-sync"));
        assert!(is_script_tool_user_agent("PowerShell/7.4 Mozilla/5.0"));
        // Legitimate official Azure/Graph Python SDK and real browsers remain benign.
        assert!(!is_script_tool_user_agent("azsdk-python-identity/1.15 azure-sdk python-requests/2.31.0"));
        assert!(!is_script_tool_user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) Edg/130.0"));

        // AI surface token boundaries: avoid substring FPs like FullMesh / Hallmark / DB Cursor.
        let benign_fullmesh = EntraSignInRecord {
            app_display_name: String::from("FullMesh Network Portal"),
            resource_display_name: String::from("Hallmark HR Directory"),
            ..EntraSignInRecord::default()
        };
        assert!(!is_ai_application_surface(&benign_fullmesh));
        let benign_db_cursor = EntraSignInRecord {
            app_display_name: String::from("PostgreSQL Database Cursor Monitor"),
            ..EntraSignInRecord::default()
        };
        assert!(!is_ai_application_surface(&benign_db_cursor));
        let real_llm = EntraSignInRecord {
            app_display_name: String::from("Internal LLM Gateway"),
            ..EntraSignInRecord::default()
        };
        assert!(is_ai_application_surface(&real_llm));
        let real_cursor = EntraSignInRecord {
            app_display_name: String::from("Cursor IDE"),
            ..EntraSignInRecord::default()
        };
        assert!(is_ai_application_surface(&real_cursor));

        // Underscore/hyphen ROPC protocol variants must be recognized.
        let ropc_rec = EntraSignInRecord {
            authentication_protocol: String::from("resource_owner_password"),
            ..EntraSignInRecord::default()
        };
        assert!(is_ropc_protocol(&ropc_rec));
    }
}
