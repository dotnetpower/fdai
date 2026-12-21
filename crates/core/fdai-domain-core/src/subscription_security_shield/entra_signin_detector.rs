//! Pure-Rust, Zero-I/O Azure Entra ID Sign-in Log Normalizer & Behavioral Threat Detector.
//!
//! Unifies three real-world Entra ID sign-in schemas into one deterministic detection pipeline:
//! 1. Microsoft Graph `/v1.0/auditLogs/signIns` nested JSON (`status.errorCode`, `riskEventTypes_v2` array, `location.geoCoordinates`)
//! 2. Azure Log Analytics `SigninLogs` / `AADServicePrincipalSignInLogs` flattened rows (`ResultType`, `RiskEventTypes_V2`, `RiskState`)
//! 3. Microsoft Graph / Entra Portal dot-notation flattened CSV exports (RFC-4180 quoted JSON arrays, UTF-8 BOM)
//!
//! Detects:
//! - High-risk Identity Protection sign-ins (`atRisk`, `high`/`medium` risk, `maliciousIPAddress`, `anonymizedIPAddress`,
//!   `unlikelyTravel`, `unfamiliarFeatures`, `passwordSpray`, `leakedCredentials`, `verifiedThreatActorIP`) with compromise escalation on success
//! - IP-fanout Password Spray (distinct failed users per IP with corporate NAT proxy confounder control & compromise escalation)
//! - Impossible Travel (Haversine distance >= 500km, speed >= 800km/h within 12h across distinct IPs)
//! - MFA Fatigue (`500121` burst within 30m, escalated on subsequent success)
//! - Post-Denial Breakout (`>= 5` credential failures followed by success within 15m, feeding `INV-12`)
//! - Noise suppression for benign device/token/MFA-prompt codes (`50155`, `70044`, `50140`, `50074`, etc.)
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde_json::Value;

pub const MAX_ENTRA_SIGNIN_SIGNALS: usize = 2_048;
pub const MAX_CSV_ROWS_PARSED: usize = 250_000;
pub const MAX_TRACKED_ENTRA_ACTORS: usize = 65_536;
pub const IP_SPRAY_DISTINCT_USER_THRESHOLD: usize = 5;
pub const USER_BRUTE_FORCE_FAILURE_THRESHOLD: usize = 15;
pub const NAT_PROXY_MIN_SUCCESS_USERS: usize = 50;
pub const NAT_PROXY_SUCCESS_TO_FAIL_RATIO: usize = 5;
pub const IMPOSSIBLE_TRAVEL_MIN_KM: f64 = 500.0;
pub const IMPOSSIBLE_TRAVEL_MIN_KMH: f64 = 800.0;
pub const IMPOSSIBLE_TRAVEL_MAX_WINDOW_MS: i64 = 12 * 3_600 * 1_000;
pub const MFA_FATIGUE_WINDOW_MS: i64 = 30 * 60 * 1_000;
pub const MFA_FATIGUE_MIN_DENIALS: usize = 3;
pub const POST_DENIAL_BREAKOUT_WINDOW_MS: i64 = 15 * 60 * 1_000;
pub const POST_DENIAL_BREAKOUT_MIN_FAILS: usize = 5;
pub const CA_BLOCK_BURST_THRESHOLD: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntraSignInErrorClass {
    Success,
    CredentialOrLockout,
    MfaChallengeRequired,
    MfaDenied,
    InvalidClientSecret,
    ExpiredClientSecret,
    InvalidClientCertificate,
    UnregisteredAppOrSp,
    ConditionalAccessBlocked,
    BenignDeviceOrSessionNoise,
    OtherFailure,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntraSignInRecord {
    pub timestamp_ms: i64,
    pub user_principal_name: String,
    pub ip_address: String,
    pub error_code: Option<i64>,
    pub explicit_failure: bool,
    pub conditional_access_status: String,
    pub risk_state: String,
    pub risk_level_during_signin: String,
    pub risk_detail: String,
    pub risk_event_types: Vec<String>,
    pub country_or_region: String,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub user_agent: String,
    pub client_app_used: String,
    pub app_display_name: String,
    pub is_managed: Option<bool>,
    pub is_compliant: Option<bool>,
    pub authentication_protocol: String,
    pub authentication_requirement: String,
    pub app_id: String,
    pub resource_display_name: String,
    pub sp_credential_key_id: String,
    pub sp_credential_thumbprint: String,
    pub managed_identity_type: String,
    pub federated_credential_id: String,
    pub service_principal_id: String,
    pub service_principal_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntraSignInDetectionSummary {
    pub records_evaluated: usize,
    pub success_count: usize,
    pub credential_failure_count: usize,
    pub mfa_denied_count: usize,
    pub ca_blocked_count: usize,
    pub benign_noise_suppressed: usize,
    pub high_risk_events: usize,
    pub high_risk_compromises: usize,
    pub spray_ips_detected: usize,
    pub spray_ips_compromised: usize,
    pub nat_proxy_dampened_ips: usize,
    pub impossible_travel_users: usize,
    pub impossible_travel_pairs: usize,
    pub mfa_fatigue_users: usize,
    pub post_denial_breakout_users: usize,
    pub user_bruteforce_actors: usize,
    pub mfa_challenge_required_count: usize,
    pub invalid_client_secret_count: usize,
    pub ropc_bypass_events: usize,
    pub mfa_less_ai_app_events: usize,
    pub batch_relogin_ips: usize,
    pub parallel_client_bursts: usize,
    pub sp_secret_replay_events: usize,
    pub script_ua_anomalies: usize,
    pub distributed_spray_waves: usize,
    pub expired_client_secret_count: usize,
    pub invalid_client_cert_count: usize,
    pub unregistered_app_probe_count: usize,
    pub mfa_block_to_sf_bypass_events: usize,
    pub cognitive_token_events: usize,
    pub mfa_fatigue_compromises: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntraSignInDetectionReport {
    pub signals: Vec<SecurityActivitySignal>,
    pub summary: EntraSignInDetectionSummary,
}

/// Classifies Entra ID `status.errorCode` / `ResultType` into semantic security buckets.
/// Prevents benign device-auth retries (`50155`), session expirations (`70044`), and normal MFA
/// prompts (`50074`, `50076`, `50079`) from flooding `DeniedProbeAttempt` / `INV-12`.
#[must_use]
pub const fn classify_entra_error_code(error_code: i64) -> EntraSignInErrorClass {
    match error_code {
        0 => EntraSignInErrorClass::Success,
        50126 | 50053 | 50034 | 50055 | 50056 | 50057 | 50144 => {
            EntraSignInErrorClass::CredentialOrLockout
        }
        50074 | 50076 | 50079 => EntraSignInErrorClass::MfaChallengeRequired,
        500121 | 50089 => EntraSignInErrorClass::MfaDenied,
        7000215 | 7000216 => EntraSignInErrorClass::InvalidClientSecret,
        7000222 => EntraSignInErrorClass::ExpiredClientSecret,
        700027 | 7000274 | 7000218 => EntraSignInErrorClass::InvalidClientCertificate,
        700016 | 7000229 | 7000112 => EntraSignInErrorClass::UnregisteredAppOrSp,
        53003 | 53000 | 53001 | 53002 | 530032 | 530034 | 53004 => {
            EntraSignInErrorClass::ConditionalAccessBlocked
        }
        50155 | 70044 | 50140 | 50078 | 50133 | 50072 | 50097 | 50158 => {
            EntraSignInErrorClass::BenignDeviceOrSessionNoise
        }
        _ => EntraSignInErrorClass::OtherFailure,
    }
}

/// Deterministic zero-dependency RFC3339 / ISO-8601 UTC timestamp parser returning Unix epoch ms.
#[must_use]
pub fn parse_iso8601_utc_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 19 || !s.is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || !(b[10] == b'T' || b[10] == b't' || b[10] == b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let year: i64 = s[0..4].parse().ok()?;
    let month: u32 = s[5..7].parse().ok()?;
    let day: u32 = s[8..10].parse().ok()?;
    let hour: i64 = s[11..13].parse().ok()?;
    let minute: i64 = s[14..16].parse().ok()?;
    let second: i64 = s[17..19].parse().ok()?;
    if !(1970..=2200).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || !(0..=23).contains(&hour)
        || !(0..=59).contains(&minute)
        || !(0..=60).contains(&second)
    {
        return None;
    }

    let mut rest = &s[19..];
    let mut millis: i64 = 0;
    if let Some(after_dot) = rest.strip_prefix('.') {
        let frac_len = after_dot.bytes().take_while(u8::is_ascii_digit).count();
        if frac_len == 0 {
            return None;
        }
        let frac = &after_dot[..frac_len];
        let mut scaled = [b'0'; 3];
        for (i, ch) in frac.bytes().take(3).enumerate() {
            scaled[i] = ch;
        }
        millis = std::str::from_utf8(&scaled).ok()?.parse::<i64>().ok()?;
        rest = &after_dot[frac_len..];
    }

    let tz_offset_secs: i64 = if rest.is_empty() || rest.eq_ignore_ascii_case("Z") {
        0
    } else if rest.len() == 6
        && (rest.starts_with('+') || rest.starts_with('-'))
        && rest.as_bytes()[3] == b':'
    {
        let sign = if rest.starts_with('-') { -1_i64 } else { 1_i64 };
        let oh: i64 = rest[1..3].parse().ok()?;
        let om: i64 = rest[4..6].parse().ok()?;
        if !(0..=23).contains(&oh) || !(0..=59).contains(&om) {
            return None;
        }
        sign * (oh * 3600 + om * 60)
    } else {
        return None;
    };

    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let d = i64::from(day);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days_since_epoch = era * 146_097 + doe - 719_468;

    let total_secs = days_since_epoch
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second.min(59))?
        .checked_sub(tz_offset_secs)?;
    total_secs.checked_mul(1_000)?.checked_add(millis)
}

/// Computes great-circle distance in kilometers via Haversine formula with NaN/bounds guards.
#[must_use]
pub fn haversine_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    if !lat1.is_finite()
        || !lon1.is_finite()
        || !lat2.is_finite()
        || !lon2.is_finite()
        || !(-90.0..=90.0).contains(&lat1)
        || !(-90.0..=90.0).contains(&lat2)
        || !(-180.0..=180.0).contains(&lon1)
        || !(-180.0..=180.0).contains(&lon2)
    {
        return 0.0;
    }
    const EARTH_RADIUS_KM: f64 = 6_371.0;
    let p1 = lat1.to_radians();
    let p2 = lat2.to_radians();
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * a.clamp(0.0, 1.0).sqrt().asin()
}

fn normalize_risk_token(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("none")
        || trimmed == "[]"
        || trimmed.eq_ignore_ascii_case("null")
    {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if low == "anonymousipaddress" {
        Some(String::from("anonymizedipaddress"))
    } else {
        Some(low)
    }
}

/// Parses Entra risk event types from JSON arrays, JSON-encoded array strings (`"[\"unlikelyTravel\"]"`),
/// comma-separated strings, or single strings into deduplicated lowercase tokens.
#[must_use]
pub fn parse_risk_event_tokens_str(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "[]" || trimmed.eq_ignore_ascii_case("none") {
        return Vec::new();
    }
    let mut set = BTreeSet::new();
    if trimmed.starts_with('[') {
        if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(trimmed) {
            for item in items {
                if let Some(s) = item.as_str() {
                    if let Some(tok) = normalize_risk_token(s) {
                        set.insert(tok);
                    }
                }
            }
            return set.into_iter().collect();
        }
    }
    for part in trimmed.trim_matches(|c| c == '[' || c == ']').split(',') {
        if let Some(tok) = normalize_risk_token(part) {
            set.insert(tok);
        }
    }
    set.into_iter().collect()
}

/// Extracts normalized risk event tokens from any Entra JSON row (`riskEventTypes_v2`,
/// `RiskEventTypes_V2`, `riskEventTypes`, `RiskEventTypes`, `riskEventType`).
#[must_use]
pub fn extract_risk_event_types_from_value(row: &Value) -> Vec<String> {
    let mut set = BTreeSet::new();
    for key in [
        "riskEventTypes_v2",
        "RiskEventTypes_V2",
        "riskEventTypes",
        "RiskEventTypes",
        "riskEventType",
        "risk_event_types",
    ] {
        let Some(val) = row.get(key) else {
            continue;
        };
        match val {
            Value::Array(arr) => {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        if let Some(tok) = normalize_risk_token(s) {
                            set.insert(tok);
                        }
                    }
                }
            }
            Value::String(s) => {
                for tok in parse_risk_event_tokens_str(s) {
                    set.insert(tok);
                }
            }
            _ => {}
        }
    }
    set.into_iter().collect()
}

fn json_str<'a>(row: &'a Value, keys: &[&str]) -> &'a str {
    for k in keys {
        if let Some(s) = row.get(*k).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                return trimmed;
            }
        }
    }
    ""
}

fn json_i64(val: &Value) -> Option<i64> {
    if let Some(n) = val.as_i64() {
        return Some(n);
    }
    if let Some(n) = val.as_u64() {
        return i64::try_from(n).ok();
    }
    if let Some(s) = val.as_str() {
        return s.trim().parse::<i64>().ok();
    }
    None
}

fn json_f64(val: &Value) -> Option<f64> {
    if let Some(n) = val.as_f64() {
        return n.is_finite().then_some(n);
    }
    if let Some(s) = val.as_str() {
        let parsed = s.trim().parse::<f64>().ok()?;
        return parsed.is_finite().then_some(parsed);
    }
    None
}

fn json_bool(val: &Value) -> Option<bool> {
    if let Some(b) = val.as_bool() {
        return Some(b);
    }
    if let Some(n) = val.as_i64() {
        return match n {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };
    }
    if let Some(s) = val.as_str() {
        let low = s.trim().to_ascii_lowercase();
        if low == "true" || low == "1" {
            return Some(true);
        }
        if low == "false" || low == "0" {
            return Some(false);
        }
    }
    None
}

fn decode_ca_status(row: &Value) -> String {
    let s = json_str(row, &["conditionalAccessStatus", "ConditionalAccessStatus"]);
    if !s.is_empty() {
        return s.to_ascii_lowercase();
    }
    for key in ["conditionalAccessStatus", "ConditionalAccessStatus"] {
        if let Some(n) = row.get(key).and_then(json_i64) {
            return match n {
                0 => String::from("success"),
                1 => String::from("failure"),
                2 => String::from("notapplied"),
                _ => String::new(),
            };
        }
    }
    String::new()
}

fn decode_risk_state(row: &Value) -> String {
    let s = json_str(row, &["riskState", "RiskState", "risk_state"]);
    if !s.is_empty() {
        return s.to_ascii_lowercase();
    }
    for key in ["riskState", "RiskState", "risk_state"] {
        if let Some(n) = row.get(key).and_then(json_i64) {
            return match n {
                0 => String::from("none"),
                1 => String::from("confirmedsafe"),
                2 => String::from("remediated"),
                3 => String::from("dismissed"),
                4 => String::from("atrisk"),
                5 => String::from("confirmedcompromised"),
                _ => String::new(),
            };
        }
    }
    String::new()
}

fn decode_risk_level(row: &Value) -> String {
    let s = json_str(
        row,
        &[
            "riskLevelDuringSignIn",
            "RiskLevelDuringSignIn",
            "riskLevelAggregated",
            "RiskLevelAggregated",
            "riskLevel",
            "RiskLevel",
            "risk_level",
        ],
    );
    if !s.is_empty() {
        return s.to_ascii_lowercase();
    }
    for key in [
        "riskLevelDuringSignIn",
        "RiskLevelDuringSignIn",
        "riskLevelAggregated",
        "RiskLevelAggregated",
        "riskLevel",
        "RiskLevel",
    ] {
        if let Some(n) = row.get(key).and_then(json_i64) {
            return match n {
                0 => String::from("none"),
                1 | 10 => String::from("low"),
                2 | 50 => String::from("medium"),
                3 | 100 => String::from("high"),
                _ => String::new(),
            };
        }
    }
    String::new()
}

fn extract_error_code(row: &Value) -> Option<i64> {
    if let Some(v) = row.pointer("/status/errorCode") {
        if let Some(code) = json_i64(v) {
            return Some(code);
        }
    }
    for key in [
        "status.errorCode",
        "ErrorCode",
        "ResultType",
        "resultType",
        "errorCode",
        "error_code",
    ] {
        if let Some(v) = row.get(key) {
            if let Some(code) = json_i64(v) {
                return Some(code);
            }
        }
    }
    None
}

fn extract_geo_coords(row: &Value) -> (Option<f64>, Option<f64>) {
    let lat = row
        .pointer("/location/geoCoordinates/latitude")
        .or_else(|| row.get("location.geoCoordinates.latitude"))
        .or_else(|| row.pointer("/LocationDetails/geoCoordinates/latitude"))
        .or_else(|| row.get("Latitude"))
        .or_else(|| row.get("latitude"))
        .and_then(json_f64);
    let lon = row
        .pointer("/location/geoCoordinates/longitude")
        .or_else(|| row.get("location.geoCoordinates.longitude"))
        .or_else(|| row.pointer("/LocationDetails/geoCoordinates/longitude"))
        .or_else(|| row.get("Longitude"))
        .or_else(|| row.get("longitude"))
        .and_then(json_f64);
    match (lat, lon) {
        (Some(la), Some(lo)) if !(la == 0.0 && lo == 0.0) => (Some(la), Some(lo)),
        _ => (None, None),
    }
}

fn extract_country(row: &Value) -> String {
    if let Some(c) = row
        .pointer("/location/countryOrRegion")
        .or_else(|| row.get("location.countryOrRegion"))
        .or_else(|| row.pointer("/LocationDetails/countryOrRegion"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return c.to_ascii_uppercase();
    }
    let fallback = json_str(
        row,
        &["Country", "Location", "origin_country", "countryOrRegion", "country"],
    );
    if !fallback.is_empty() {
        return fallback.to_ascii_uppercase();
    }
    String::new()
}

/// Normalizes a single JSON object (Graph nested, Log Analytics row, or dot-notation flattened)
/// into a canonical `EntraSignInRecord`.
#[must_use]
pub fn parse_entra_signin_record_from_json(row: &Value, default_ts_ms: i64) -> EntraSignInRecord {
    let mut ts = default_ts_ms;
    for k in ["eventTimestampMs", "timestampMs", "timeGeneratedMs", "ts_ms"] {
        if let Some(n) = row.get(k).and_then(Value::as_i64) {
            if n > 0 {
                ts = n;
                break;
            }
        }
    }
    if ts == default_ts_ms {
        for k in [
            "createdDateTime",
            "Timestamp",
            "TimeGenerated",
            "timeGenerated",
            "activityDateTime",
            "detectedDateTime",
            "timestamp",
            "eventTime",
        ] {
            if let Some(s) = row.get(k).and_then(Value::as_str) {
                if let Some(parsed) = parse_iso8601_utc_ms(s) {
                    ts = parsed;
                    break;
                }
            }
        }
    }

    let user = {
        let u = json_str(
            row,
            &[
                "userPrincipalName",
                "UserPrincipalName",
                "AccountUpn",
                "AlternateSignInName",
                "user_principal_name",
                "servicePrincipalName",
                "ServicePrincipalName",
                "actor",
            ],
        );
        if !u.is_empty() {
            u.to_string()
        } else {
            row.pointer("/initiatedBy/user/userPrincipalName")
                .or_else(|| row.pointer("/initiatedBy/app/displayName"))
                .or_else(|| row.get("appDisplayName"))
                .or_else(|| row.get("Application"))
                .or_else(|| row.get("appId"))
                .or_else(|| row.get("ApplicationId"))
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("")
                .to_string()
        }
    };

    let ip = json_str(row, &["ipAddress", "IPAddress", "ip_address", "source_ip"]).to_string();
    let error_code = extract_error_code(row);
    let result_str = json_str(row, &["result", "status"]).to_ascii_lowercase();
    let explicit_failure = error_code.is_none() && (result_str == "failure" || result_str == "failed");
    let (latitude, longitude) = extract_geo_coords(row);

    let is_managed = row
        .pointer("/deviceDetail/isManaged")
        .or_else(|| row.get("deviceDetail.isManaged"))
        .or_else(|| row.get("IsManaged"))
        .and_then(json_bool);
    let is_compliant = row
        .pointer("/deviceDetail/isCompliant")
        .or_else(|| row.get("deviceDetail.isCompliant"))
        .or_else(|| row.get("IsCompliant"))
        .and_then(json_bool);

    EntraSignInRecord {
        timestamp_ms: ts,
        user_principal_name: user,
        ip_address: ip,
        error_code,
        explicit_failure,
        conditional_access_status: decode_ca_status(row),
        risk_state: decode_risk_state(row),
        risk_level_during_signin: decode_risk_level(row),
        risk_detail: json_str(row, &["riskDetail", "RiskDetail", "risk_detail"]).to_ascii_lowercase(),
        risk_event_types: extract_risk_event_types_from_value(row),
        country_or_region: extract_country(row),
        latitude,
        longitude,
        user_agent: json_str(row, &["userAgent", "UserAgent", "user_agent"]).to_string(),
        client_app_used: json_str(row, &["clientAppUsed", "ClientAppUsed"]).to_string(),
        app_display_name: json_str(row, &["appDisplayName", "AppDisplayName", "Application"]).to_string(),
        is_managed,
        is_compliant,
        authentication_protocol: json_str(
            row,
            &["authenticationProtocol", "AuthenticationProtocol"],
        )
        .to_ascii_lowercase(),
        authentication_requirement: json_str(
            row,
            &["authenticationRequirement", "AuthenticationRequirement"],
        )
        .to_ascii_lowercase(),
        app_id: json_str(row, &["appId", "AppId", "ApplicationId", "servicePrincipalId"]).to_string(),
        resource_display_name: json_str(
            row,
            &["resourceDisplayName", "ResourceDisplayName", "resourceId", "ResourceId"],
        )
        .to_string(),
        sp_credential_key_id: json_str(
            row,
            &[
                "servicePrincipalCredentialKeyId",
                "ServicePrincipalCredentialKeyId",
                "credentialKeyId",
                "CredentialKeyId",
            ],
        )
        .to_string(),
        sp_credential_thumbprint: json_str(
            row,
            &[
                "servicePrincipalCredentialThumbprint",
                "ServicePrincipalCredentialThumbprint",
                "thumbprint",
            ],
        )
        .to_string(),
        managed_identity_type: json_str(
            row,
            &["managedIdentityType", "ManagedIdentityType"],
        )
        .to_string(),
        federated_credential_id: json_str(
            row,
            &["federatedCredentialId", "FederatedCredentialId"],
        )
        .to_string(),
        service_principal_id: json_str(
            row,
            &["servicePrincipalId", "ServicePrincipalId"],
        )
        .to_string(),
        service_principal_name: json_str(
            row,
            &["servicePrincipalName", "ServicePrincipalName"],
        )
        .to_string(),
    }
}

/// Zero-dependency RFC-4180 CSV line parser handling quoted fields, embedded commas, and `""` escapes.
#[must_use]
pub fn parse_rfc4180_csv_row(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    current.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                current.push(ch);
            }
        } else {
            match ch {
                '"' if current.is_empty() => {
                    in_quotes = true;
                }
                ',' => {
                    fields.push(std::mem::take(&mut current));
                }
                '\r' => {}
                _ => current.push(ch),
            }
        }
    }
    fields.push(current);
    fields
}

#[derive(Default)]
struct CsvColumnMap {
    created_dt: Option<usize>,
    upn: Option<usize>,
    sp_name: Option<usize>,
    ip: Option<usize>,
    err_code: Option<usize>,
    ca_status: Option<usize>,
    risk_state: Option<usize>,
    risk_lvl_signin: Option<usize>,
    risk_lvl_agg: Option<usize>,
    risk_detail: Option<usize>,
    risk_events: Option<usize>,
    risk_events_v2: Option<usize>,
    country: Option<usize>,
    lat: Option<usize>,
    lon: Option<usize>,
    ua: Option<usize>,
    client_app: Option<usize>,
    app_name: Option<usize>,
    is_managed: Option<usize>,
    is_compliant: Option<usize>,
    auth_proto: Option<usize>,
    auth_req: Option<usize>,
    app_id: Option<usize>,
    resource_name: Option<usize>,
}

impl CsvColumnMap {
    fn from_headers(headers: &[String]) -> Self {
        let mut map = Self::default();
        for (i, h) in headers.iter().enumerate() {
            let key = h.trim().trim_start_matches('\u{feff}').to_ascii_lowercase();
            match key.as_str() {
                "createddatetime" | "timegenerated" | "date (utc)" => map.created_dt = Some(i),
                "userprincipalname" | "username" => map.upn = Some(i),
                "serviceprincipalname" => map.sp_name = Some(i),
                "ipaddress" | "ip address" => map.ip = Some(i),
                "status.errorcode" | "resulttype" | "sign-in error code" | "errorcode" => {
                    map.err_code = Some(i)
                }
                "conditionalaccessstatus" | "conditional access" => map.ca_status = Some(i),
                "riskstate" | "risk state" => map.risk_state = Some(i),
                "risklevelduringsignin" | "risk level (sign-in)" => map.risk_lvl_signin = Some(i),
                "risklevelaggregated" | "risk level (aggregated)" => map.risk_lvl_agg = Some(i),
                "riskdetail" | "risk detail" => map.risk_detail = Some(i),
                "riskeventtypes" => map.risk_events = Some(i),
                "riskeventtypes_v2" | "risk event types" => map.risk_events_v2 = Some(i),
                "location.countryorregion" | "country" => map.country = Some(i),
                "location.geocoordinates.latitude" | "latitude" => map.lat = Some(i),
                "location.geocoordinates.longitude" | "longitude" => map.lon = Some(i),
                "useragent" | "user agent" => map.ua = Some(i),
                "clientappused" | "client app" => map.client_app = Some(i),
                "appdisplayname" | "application" => map.app_name = Some(i),
                "devicedetail.ismanaged" | "managed" => map.is_managed = Some(i),
                "devicedetail.iscompliant" | "compliant" => map.is_compliant = Some(i),
                "authenticationprotocol" | "authentication protocol" => map.auth_proto = Some(i),
                "authenticationrequirement" | "authentication requirement" => {
                    map.auth_req = Some(i)
                }
                "appid" | "application id" | "serviceprincipalid" => map.app_id = Some(i),
                "resourcedisplayname" | "resource" | "resourceid" => {
                    map.resource_name = Some(i)
                }
                _ => {}
            }
        }
        map
    }
}

fn col_val(cols: &[String], idx: Option<usize>) -> &str {
    idx.and_then(|i| cols.get(i)).map(String::as_str).unwrap_or("").trim()
}

fn parse_bool_str(raw: &str) -> Option<bool> {
    let low = raw.trim().to_ascii_lowercase();
    if low == "true" || low == "1" {
        Some(true)
    } else if low == "false" || low == "0" {
        Some(false)
    } else {
        None
    }
}

/// Zero-dependency RFC-4180 CSV record splitter supporting embedded newlines inside quoted fields,
/// `""` escaped quotes, and UTF-8 BOM stripping, bounded by `max_rows`.
fn parse_rfc4180_csv_records(csv_text: &str, max_rows: usize) -> Vec<Vec<String>> {
    let text = csv_text.trim_start_matches('\u{feff}');
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    let mut field_started = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(ch);
            }
            continue;
        }
        match ch {
            '"' if !field_started => {
                in_quotes = true;
                field_started = true;
            }
            ',' => {
                row.push(std::mem::take(&mut field));
                field_started = false;
            }
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    let _ = chars.next();
                }
                if !row.is_empty() || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    if rows.len() > max_rows {
                        return rows;
                    }
                }
                field_started = false;
            }
            '\n' => {
                if !row.is_empty() || !field.is_empty() {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    if rows.len() > max_rows {
                        return rows;
                    }
                }
                field_started = false;
            }
            _ => {
                field.push(ch);
                field_started = true;
            }
        }
    }
    if !row.is_empty() || !field.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Streams a UTF-8 (with optional BOM) Entra ID Sign-in Log CSV export into `EntraSignInRecord`s,
/// supporting multiline quoted fields and bounded by `MAX_CSV_ROWS_PARSED`.
#[must_use]
pub fn parse_entra_signin_csv(csv_text: &str, default_ts_ms: i64) -> Vec<EntraSignInRecord> {
    let mut records = parse_rfc4180_csv_records(csv_text, MAX_CSV_ROWS_PARSED).into_iter();
    let Some(headers) = records.next() else {
        return Vec::new();
    };
    let cmap = CsvColumnMap::from_headers(&headers);

    let mut out = Vec::new();
    for cols in records.take(MAX_CSV_ROWS_PARSED) {
        if cols.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let ts = parse_iso8601_utc_ms(col_val(&cols, cmap.created_dt)).unwrap_or(default_ts_ms);
        let upn = {
            let u = col_val(&cols, cmap.upn);
            if !u.is_empty() {
                u.to_string()
            } else {
                col_val(&cols, cmap.sp_name).to_string()
            }
        };
        let err_raw = col_val(&cols, cmap.err_code);
        let error_code = err_raw.parse::<i64>().ok();
        let mut risk_set = BTreeSet::new();
        for tok in parse_risk_event_tokens_str(col_val(&cols, cmap.risk_events_v2)) {
            risk_set.insert(tok);
        }
        for tok in parse_risk_event_tokens_str(col_val(&cols, cmap.risk_events)) {
            risk_set.insert(tok);
        }
        let lat_opt = col_val(&cols, cmap.lat).parse::<f64>().ok().filter(|v| v.is_finite());
        let lon_opt = col_val(&cols, cmap.lon).parse::<f64>().ok().filter(|v| v.is_finite());
        let (latitude, longitude) = match (lat_opt, lon_opt) {
            (Some(la), Some(lo)) if !(la == 0.0 && lo == 0.0) => (Some(la), Some(lo)),
            _ => (None, None),
        };
        let risk_lvl = {
            let s = col_val(&cols, cmap.risk_lvl_signin);
            if !s.is_empty() && !s.eq_ignore_ascii_case("none") {
                s.to_ascii_lowercase()
            } else {
                col_val(&cols, cmap.risk_lvl_agg).to_ascii_lowercase()
            }
        };

        out.push(EntraSignInRecord {
            timestamp_ms: ts,
            user_principal_name: upn,
            ip_address: col_val(&cols, cmap.ip).to_string(),
            error_code,
            explicit_failure: false,
            conditional_access_status: col_val(&cols, cmap.ca_status).to_ascii_lowercase(),
            risk_state: col_val(&cols, cmap.risk_state).to_ascii_lowercase(),
            risk_level_during_signin: risk_lvl,
            risk_detail: col_val(&cols, cmap.risk_detail).to_ascii_lowercase(),
            risk_event_types: risk_set.into_iter().collect(),
            country_or_region: col_val(&cols, cmap.country).to_ascii_uppercase(),
            latitude,
            longitude,
            user_agent: col_val(&cols, cmap.ua).to_string(),
            client_app_used: col_val(&cols, cmap.client_app).to_string(),
            app_display_name: col_val(&cols, cmap.app_name).to_string(),
            is_managed: parse_bool_str(col_val(&cols, cmap.is_managed)),
            is_compliant: parse_bool_str(col_val(&cols, cmap.is_compliant)),
            authentication_protocol: col_val(&cols, cmap.auth_proto).to_ascii_lowercase(),
            authentication_requirement: col_val(&cols, cmap.auth_req).to_ascii_lowercase(),
            app_id: col_val(&cols, cmap.app_id).to_string(),
            resource_display_name: col_val(&cols, cmap.resource_name).to_string(),
            ..EntraSignInRecord::default()
        });
    }
    out
}

/// End-to-end CSV evaluation helper.
#[must_use]
pub fn evaluate_entra_signin_csv(csv_text: &str, default_ts_ms: i64) -> EntraSignInDetectionReport {
    let records = parse_entra_signin_csv(csv_text, default_ts_ms);
    evaluate_entra_signin_records(&records, default_ts_ms)
}

fn is_high_risk_event_token(tok: &str) -> bool {
    matches!(
        tok,
        "passwordspray"
            | "verifiedthreatactorip"
            | "leakedcredentials"
            | "maliciousipaddress"
            | "maliciousipaddressvalidcredentialsblockedip"
            | "anomalousserviceprincipal"
            | "anonymizedipaddress"
            | "unlikelytravel"
            | "unfamiliarfeatures"
            | "mcasimpossibletravel"
            | "impossibletravel"
            | "tokenissueranomaly"
            | "anomaloustoken"
            | "attackerinthemiddle"
            | "aitm"
            | "tokenreplay"
            | "primaryrefreshtokenanomaly"
            | "mcassuspiciousinboxmanipulationrules"
            | "investigationsthreatintelligence"
            | "investigationsthreatintelligencesigninlinked"
            | "aadthreatintel"
            | "suspiciousbrowser"
            | "adminconfirmedusercompromised"
    )
}

#[derive(Default)]
struct IpStats {
    cred_failed_users: BTreeSet<String>,
    cred_fail_count: usize,
    success_users: BTreeSet<String>,
    mfa_challenged_users: BTreeSet<String>,
    ca_blocked_count: usize,
    last_ts_ms: i64,
}

#[derive(Clone)]
struct SuccessGeoPoint {
    ts_ms: i64,
    lat: f64,
    lon: f64,
    country: String,
    ip: String,
}

#[derive(Default)]
struct UserTemporalStats {
    cred_fail_timestamps: Vec<i64>,
    mfa_denied_timestamps: Vec<i64>,
    success_timestamps: Vec<i64>,
    success_geo_points: Vec<SuccessGeoPoint>,
    ca_blocked_count: usize,
    last_ts_ms: i64,
}

/// Evaluates normalized Entra ID Sign-in records deterministically and returns prioritized
/// `SecurityActivitySignal`s + quantitative detection summary.
#[must_use]
pub fn evaluate_entra_signin_records(
    records: &[EntraSignInRecord],
    default_ts_ms: i64,
) -> EntraSignInDetectionReport {
    let mut summary = EntraSignInDetectionSummary {
        records_evaluated: records.len(),
        ..EntraSignInDetectionSummary::default()
    };
    let mut signals: Vec<SecurityActivitySignal> = Vec::new();
    let mut ip_stats: BTreeMap<String, IpStats> = BTreeMap::new();
    let mut user_stats: BTreeMap<String, UserTemporalStats> = BTreeMap::new();
    let mut high_risk_dedup: BTreeSet<(String, String, bool)> = BTreeSet::new();

    for (idx, rec) in records.iter().enumerate() {
        let ts = if rec.timestamp_ms > 0 {
            rec.timestamp_ms
        } else {
            default_ts_ms
        };
        let user_key = rec.user_principal_name.trim().to_ascii_lowercase();
        let ip_key = rec.ip_address.trim().to_string();
        let actor_label = if !user_key.is_empty() {
            user_key.as_str()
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

        match err_class {
            EntraSignInErrorClass::Success => summary.success_count += 1,
            EntraSignInErrorClass::CredentialOrLockout => summary.credential_failure_count += 1,
            EntraSignInErrorClass::MfaChallengeRequired => {
                summary.mfa_challenge_required_count += 1
            }
            EntraSignInErrorClass::MfaDenied => summary.mfa_denied_count += 1,
            EntraSignInErrorClass::InvalidClientSecret => {
                summary.invalid_client_secret_count += 1
            }
            EntraSignInErrorClass::ExpiredClientSecret => {
                summary.expired_client_secret_count += 1
            }
            EntraSignInErrorClass::InvalidClientCertificate => {
                summary.invalid_client_cert_count += 1
            }
            EntraSignInErrorClass::UnregisteredAppOrSp => {
                summary.unregistered_app_probe_count += 1
            }
            EntraSignInErrorClass::ConditionalAccessBlocked => summary.ca_blocked_count += 1,
            EntraSignInErrorClass::BenignDeviceOrSessionNoise => {
                summary.benign_noise_suppressed += 1
            }
            EntraSignInErrorClass::OtherFailure => {}
        }

        // 1. Entra Identity Protection high-risk detection (excluding dismissed/remediated)
        let risk_resolved =
            rec.risk_state == "dismissed" || rec.risk_state == "remediated";
        let matched_risk_tokens: Vec<&str> = rec
            .risk_event_types
            .iter()
            .map(String::as_str)
            .filter(|t| is_high_risk_event_token(t))
            .collect();
        let is_at_risk =
            rec.risk_state == "atrisk" || rec.risk_state == "confirmedcompromised";
        let is_high_level = matches!(rec.risk_level_during_signin.as_str(), "high" | "critical");
        let is_medium_level = rec.risk_level_during_signin == "medium";
        let risk_triggered = !risk_resolved
            && (!matched_risk_tokens.is_empty()
                || is_at_risk
                || is_high_level
                || (is_medium_level && is_success));

        if risk_triggered {
            summary.high_risk_events += 1;
            if is_success {
                summary.high_risk_compromises += 1;
            }
            let risk_sig_tag = if !matched_risk_tokens.is_empty() {
                matched_risk_tokens.join("+")
            } else {
                format!("state:{}/level:{}", rec.risk_state, rec.risk_level_during_signin)
            };
            let wave_bucket = ts / 1_800_000;
            let dedup_key = (
                actor_label.to_string(),
                format!("{risk_sig_tag}@{wave_bucket}"),
                is_success,
            );
            if high_risk_dedup.insert(dedup_key) {
                let (kind, score, prefix) = if is_success {
                    let is_anon_or_travel = matched_risk_tokens.iter().any(|t| {
                        matches!(
                            *t,
                            "anonymizedipaddress"
                                | "maliciousipaddress"
                                | "unlikelytravel"
                                | "impossibletravel"
                                | "mcasimpossibletravel"
                        )
                    });
                    if is_anon_or_travel {
                        (
                            ActivitySignalKind::AnomalousOutboundExfiltration,
                            620_u32,
                            "COMPROMISE: High-risk Entra sign-in SUCCEEDED",
                        )
                    } else {
                        (
                            ActivitySignalKind::RbacEscalation,
                            600_u32,
                            "COMPROMISE: At-risk/high-risk Entra sign-in SUCCEEDED",
                        )
                    }
                } else {
                    let only_unfamiliar = !matched_risk_tokens.is_empty()
                        && matched_risk_tokens.iter().all(|t| *t == "unfamiliarfeatures");
                    let score = if is_high_level || is_at_risk {
                        510_u32
                    } else if only_unfamiliar {
                        420_u32
                    } else {
                        475_u32
                    };
                    (
                        ActivitySignalKind::DeniedProbeAttempt,
                        score,
                        "Entra high-risk identity detection",
                    )
                };
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-risk-{idx}-{ts}"),
                    event_time_ms: ts,
                    actor_id: actor_label.to_string(),
                    target_node_id: String::from("entra:tenant"),
                    kind,
                    anomaly_score_x100: score,
                    detail: format!(
                        "{prefix} (risk_state={}, risk_level={}, events=[{}], outcome={})",
                        rec.risk_state,
                        rec.risk_level_during_signin,
                        risk_sig_tag,
                        if is_success { "success" } else { "failure" }
                    ),
                });
            }
        }

        // 2. Track per-IP and per-user temporal/behavioral state within bounded ceilings
        if !ip_key.is_empty()
            && (ip_stats.len() < MAX_TRACKED_ENTRA_ACTORS || ip_stats.contains_key(&ip_key))
        {
            let entry = ip_stats.entry(ip_key.clone()).or_default();
            entry.last_ts_ms = entry.last_ts_ms.max(ts);
            match err_class {
                EntraSignInErrorClass::Success => {
                    if !user_key.is_empty() {
                        entry.success_users.insert(user_key.clone());
                    }
                }
                EntraSignInErrorClass::CredentialOrLockout => {
                    entry.cred_fail_count = entry.cred_fail_count.saturating_add(1);
                    if !user_key.is_empty() {
                        entry.cred_failed_users.insert(user_key.clone());
                    }
                }
                EntraSignInErrorClass::MfaChallengeRequired => {
                    if !user_key.is_empty() {
                        entry.mfa_challenged_users.insert(user_key.clone());
                    }
                }
                EntraSignInErrorClass::ConditionalAccessBlocked => {
                    entry.ca_blocked_count = entry.ca_blocked_count.saturating_add(1);
                }
                _ => {}
            }
        }

        if !user_key.is_empty()
            && (user_stats.len() < MAX_TRACKED_ENTRA_ACTORS || user_stats.contains_key(&user_key))
        {
            let u = user_stats.entry(user_key.clone()).or_default();
            u.last_ts_ms = u.last_ts_ms.max(ts);
            match err_class {
                EntraSignInErrorClass::Success => {
                    if u.success_timestamps.len() < 4_096 {
                        u.success_timestamps.push(ts);
                    }
                    let resolved_geo = match (rec.latitude, rec.longitude) {
                        (Some(lat), Some(lon)) => Some((lat, lon, rec.country_or_region.clone())),
                        _ if !ip_key.is_empty() => {
                            let off = super::offline_geoip::resolve_ip_offline(&ip_key);
                            match (off.lat, off.lon) {
                                (Some(lat), Some(lon)) => Some((
                                    lat,
                                    lon,
                                    if rec.country_or_region.is_empty() {
                                        off.country_code.unwrap_or_default()
                                    } else {
                                        rec.country_or_region.clone()
                                    },
                                )),
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    if let Some((lat, lon, country)) = resolved_geo {
                        if u.success_geo_points.len() < 512 {
                            u.success_geo_points.push(SuccessGeoPoint {
                                ts_ms: ts,
                                lat,
                                lon,
                                country,
                                ip: ip_key,
                            });
                        }
                    }
                }
                EntraSignInErrorClass::CredentialOrLockout => {
                    if u.cred_fail_timestamps.len() < 4_096 {
                        u.cred_fail_timestamps.push(ts);
                    }
                }
                EntraSignInErrorClass::MfaDenied => {
                    if u.mfa_denied_timestamps.len() < 1_024 {
                        u.mfa_denied_timestamps.push(ts);
                    }
                }
                EntraSignInErrorClass::ConditionalAccessBlocked => {
                    u.ca_blocked_count = u.ca_blocked_count.saturating_add(1);
                }
                _ => {}
            }
        }
    }

    // 3. IP-fanout Password Spray with corporate NAT proxy confounder control
    for (ip, st) in &ip_stats {
        let failed_users = st.cred_failed_users.len();
        if failed_users >= IP_SPRAY_DISTINCT_USER_THRESHOLD {
            let success_users = st.success_users.len();
            let is_nat_proxy = success_users >= NAT_PROXY_MIN_SUCCESS_USERS
                && success_users >= failed_users.saturating_mul(NAT_PROXY_SUCCESS_TO_FAIL_RATIO)
                && failed_users < 100;
            if is_nat_proxy {
                summary.nat_proxy_dampened_ips += 1;
                continue;
            }
            summary.spray_ips_detected += 1;
            let ts = if st.last_ts_ms > 0 { st.last_ts_ms } else { default_ts_ms };
            let intersected_success = st.cred_failed_users.intersection(&st.success_users).count();
            let valid_password_mfa_hits = st.mfa_challenged_users.len();
            if intersected_success > 0 {
                summary.spray_ips_compromised += 1;
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-ip-spray-compromise-{ip}-{ts}"),
                    event_time_ms: ts,
                    actor_id: ip.clone(),
                    target_node_id: String::from("entra:tenant"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 615,
                    detail: format!(
                        "COMPROMISE: Entra IP-fanout Password Spray with targeted user sign-in success (distinct_failed_users={failed_users}, cred_fails={}, compromised_users={intersected_success}, mfa_challenged_hits={valid_password_mfa_hits})",
                        st.cred_fail_count
                    ),
                });
            } else if valid_password_mfa_hits > 0 {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-ip-spray-valid-pwd-mfa-{ip}-{ts}"),
                    event_time_ms: ts,
                    actor_id: ip.clone(),
                    target_node_id: String::from("entra:tenant"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 575,
                    detail: format!(
                        "HIGH-RISK: Entra IP-fanout Password Spray matched valid password(s) paused at MFA (50074/50076) (distinct_failed_users={failed_users}, cred_fails={}, valid_pwd_mfa_hits={valid_password_mfa_hits})",
                        st.cred_fail_count
                    ),
                });
            } else {
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-ip-spray-{ip}-{ts}"),
                    event_time_ms: ts,
                    actor_id: ip.clone(),
                    target_node_id: String::from("entra:tenant"),
                    kind: ActivitySignalKind::DeniedProbeAttempt,
                    anomaly_score_x100: 525,
                    detail: format!(
                        "Entra IP-fanout Password Spray detected (distinct_failed_users={failed_users}, cred_fails={})",
                        st.cred_fail_count
                    ),
                });
            }
        }
    }

    // 4. Per-user temporal detections: Brute-Force, Post-Denial Breakout, MFA Fatigue, Impossible Travel, CA Block burst
    for (user, st) in &mut user_stats {
        let ts = if st.last_ts_ms > 0 { st.last_ts_ms } else { default_ts_ms };

        // 4a. Account-targeted credential brute force (excluding benign noise)
        if st.cred_fail_timestamps.len() >= USER_BRUTE_FORCE_FAILURE_THRESHOLD {
            summary.user_bruteforce_actors += 1;
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-user-bruteforce-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("entra:tenant"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 485,
                detail: format!(
                    "Entra credential brute-force/lockout burst ({} credential failures)",
                    st.cred_fail_timestamps.len()
                ),
            });
        }

        // 4b. Post-Denial Breakout (>=5 credential failures followed by success within 15m -> INV-12)
        if st.cred_fail_timestamps.len() >= POST_DENIAL_BREAKOUT_MIN_FAILS
            && !st.success_timestamps.is_empty()
        {
            st.cred_fail_timestamps.sort_unstable();
            st.success_timestamps.sort_unstable();
            let mut breakout_hit: Option<(i64, usize)> = None;
            for &succ_ts in &st.success_timestamps {
                let low_bound = succ_ts.saturating_sub(POST_DENIAL_BREAKOUT_WINDOW_MS);
                let recent = st
                    .cred_fail_timestamps
                    .iter()
                    .filter(|&&ft| ft >= low_bound && ft < succ_ts)
                    .count();
                if recent >= POST_DENIAL_BREAKOUT_MIN_FAILS {
                    breakout_hit = Some((succ_ts, recent));
                    break;
                }
            }
            if let Some((succ_ts, recent_fails)) = breakout_hit {
                summary.post_denial_breakout_users += 1;
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-breakout-{user}-{succ_ts}"),
                    event_time_ms: succ_ts,
                    actor_id: user.clone(),
                    target_node_id: String::from("entra:tenant"),
                    kind: ActivitySignalKind::RbacEscalation,
                    anomaly_score_x100: 590,
                    detail: format!(
                        "Entra Post-Denial Breakout: {recent_fails} credential failures followed by successful sign-in within 15m"
                    ),
                });
            }
        }

        // 4c. MFA Fatigue (500121 >= 3 within 30m; escalated if followed by success within 30m)
        if st.mfa_denied_timestamps.len() >= MFA_FATIGUE_MIN_DENIALS {
            st.mfa_denied_timestamps.sort_unstable();
            st.success_timestamps.sort_unstable();
            let mut burst_window_end: Option<(i64, usize)> = None;
            let mut left = 0_usize;
            for right in 0..st.mfa_denied_timestamps.len() {
                while st.mfa_denied_timestamps[right] - st.mfa_denied_timestamps[left]
                    > MFA_FATIGUE_WINDOW_MS
                {
                    left += 1;
                }
                let win_len = right - left + 1;
                if win_len >= MFA_FATIGUE_MIN_DENIALS {
                    burst_window_end = Some((st.mfa_denied_timestamps[right], win_len));
                }
            }
            if let Some((end_ts, count)) = burst_window_end {
                summary.mfa_fatigue_users += 1;
                let followed_by_success = st.success_timestamps.iter().any(|&s_ts| {
                    s_ts > end_ts && s_ts.saturating_sub(end_ts) <= MFA_FATIGUE_WINDOW_MS
                });
                if followed_by_success {
                    signals.push(SecurityActivitySignal {
                        signal_id: format!("entra-mfa-fatigue-compromise-{user}-{end_ts}"),
                        event_time_ms: end_ts,
                        actor_id: user.clone(),
                        target_node_id: String::from("entra:tenant"),
                        kind: ActivitySignalKind::RbacEscalation,
                        anomaly_score_x100: 630,
                        detail: format!(
                            "COMPROMISE: Entra MFA Fatigue ({count} 500121 denials in 30m followed by successful sign-in)"
                        ),
                    });
                } else {
                    signals.push(SecurityActivitySignal {
                        signal_id: format!("entra-mfa-fatigue-{user}-{end_ts}"),
                        event_time_ms: end_ts,
                        actor_id: user.clone(),
                        target_node_id: String::from("entra:tenant"),
                        kind: ActivitySignalKind::DeniedProbeAttempt,
                        anomaly_score_x100: 505,
                        detail: format!(
                            "Entra MFA Fatigue burst detected ({count} 500121 strong-auth denials in 30m)"
                        ),
                    });
                }
            }
        }

        // 4d. Impossible Travel (success -> success, distinct IPs, >=500km, >=800km/h, <=12h)
        if st.success_geo_points.len() >= 2 {
            st.success_geo_points.sort_by_key(|p| p.ts_ms);
            let mut user_pairs = 0_usize;
            let mut worst: Option<(f64, f64, i64, String, String, bool)> = None;
            for pair in st.success_geo_points.windows(2) {
                let a = &pair[0];
                let b = &pair[1];
                let dt_ms = b.ts_ms.saturating_sub(a.ts_ms);
                if dt_ms < 0 || dt_ms > IMPOSSIBLE_TRAVEL_MAX_WINDOW_MS || a.ip == b.ip {
                    continue;
                }
                let dist_km = haversine_km(a.lat, a.lon, b.lat, b.lon);
                if dist_km < IMPOSSIBLE_TRAVEL_MIN_KM {
                    continue;
                }
                // Simultaneous distant sessions (dt_ms == 0, >= 500km, distinct IPs) are classic
                // token/session replay indicators and MUST NOT be dropped by dt_ms <= 0.
                let speed_kmh = if dt_ms == 0 {
                    99_999.0
                } else {
                    dist_km / ((dt_ms as f64) / 3_600_000.0)
                };
                if speed_kmh >= IMPOSSIBLE_TRAVEL_MIN_KMH {
                    user_pairs += 1;
                    let cross_country = !a.country.is_empty()
                        && !b.country.is_empty()
                        && a.country != b.country;
                    let replace = worst
                        .as_ref()
                        .is_none_or(|(_, best_speed, _, _, _, _)| speed_kmh > *best_speed);
                    if replace {
                        worst = Some((
                            dist_km,
                            speed_kmh,
                            b.ts_ms,
                            a.country.clone(),
                            b.country.clone(),
                            cross_country,
                        ));
                    }
                }
            }
            if let Some((dist_km, speed_kmh, ev_ts, c1, c2, cross_country)) = worst {
                summary.impossible_travel_users += 1;
                summary.impossible_travel_pairs += user_pairs;
                signals.push(SecurityActivitySignal {
                    signal_id: format!("entra-impossible-travel-{user}-{ev_ts}"),
                    event_time_ms: ev_ts,
                    actor_id: user.clone(),
                    target_node_id: String::from("entra:tenant"),
                    kind: ActivitySignalKind::AnomalousOutboundExfiltration,
                    anomaly_score_x100: if cross_country { 565 } else { 515 },
                    detail: format!(
                        "Entra Impossible Travel: {:.0} km at {:.0} km/h ({} -> {}, pairs={user_pairs})",
                        dist_km,
                        speed_kmh,
                        if c1.is_empty() { "?" } else { c1.as_str() },
                        if c2.is_empty() { "?" } else { c2.as_str() }
                    ),
                });
            }
        }

        // 4e. Conditional Access repeated policy blocks (53003+)
        if st.ca_blocked_count >= CA_BLOCK_BURST_THRESHOLD {
            signals.push(SecurityActivitySignal {
                signal_id: format!("entra-ca-block-burst-{user}-{ts}"),
                event_time_ms: ts,
                actor_id: user.clone(),
                target_node_id: String::from("entra:tenant"),
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: 440,
                detail: format!(
                    "Entra repeated Conditional Access policy blocks ({} blocks)",
                    st.ca_blocked_count
                ),
            });
        }
    }

    let advanced_signals = super::entra_advanced_detectors::evaluate_entra_advanced_signals(
        records,
        default_ts_ms,
        &mut summary,
    );
    signals.extend(advanced_signals);

    // Priority ordering: highest severity first so critical signals are never evicted by cap
    signals.sort_by(|a, b| {
        b.anomaly_score_x100
            .cmp(&a.anomaly_score_x100)
            .then_with(|| a.event_time_ms.cmp(&b.event_time_ms))
            .then_with(|| a.signal_id.cmp(&b.signal_id))
    });
    signals.truncate(MAX_ENTRA_SIGNIN_SIGNALS);

    EntraSignInDetectionReport { signals, summary }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn error_code_classifier_separates_benign_device_noise_from_attacks() {
        assert_eq!(classify_entra_error_code(0), EntraSignInErrorClass::Success);
        assert_eq!(
            classify_entra_error_code(50155),
            EntraSignInErrorClass::BenignDeviceOrSessionNoise
        );
        assert_eq!(
            classify_entra_error_code(70044),
            EntraSignInErrorClass::BenignDeviceOrSessionNoise
        );
        assert_eq!(
            classify_entra_error_code(50074),
            EntraSignInErrorClass::MfaChallengeRequired
        );
        assert_eq!(
            classify_entra_error_code(50126),
            EntraSignInErrorClass::CredentialOrLockout
        );
        assert_eq!(
            classify_entra_error_code(50053),
            EntraSignInErrorClass::CredentialOrLockout
        );
        assert_eq!(classify_entra_error_code(500121), EntraSignInErrorClass::MfaDenied);
        assert_eq!(
            classify_entra_error_code(53003),
            EntraSignInErrorClass::ConditionalAccessBlocked
        );
    }

    #[test]
    fn suppresses_benign_50155_flood_while_detecting_low_and_slow_ip_spray_and_nat_control() {
        let mut records = Vec::new();
        // 100 benign 50155 device-auth retries -> MUST emit 0 signals
        for i in 0..100 {
            records.push(EntraSignInRecord {
                timestamp_ms: 1_760_000_000_000 + i * 1_000,
                user_principal_name: format!("benign{i}@example.invalid"),
                ip_address: String::from("198.51.100.10"),
                error_code: Some(50155),
                ..EntraSignInRecord::default()
            });
        }
        // True Password Spray: 1 IP tries 6 distinct users once each (50126) + 1 compromise success
        for i in 0..6 {
            records.push(EntraSignInRecord {
                timestamp_ms: 1_760_000_100_000 + i * 5_000,
                user_principal_name: format!("victim{i}@example.invalid"),
                ip_address: String::from("203.0.113.77"),
                error_code: Some(50126),
                ..EntraSignInRecord::default()
            });
        }
        records.push(EntraSignInRecord {
            timestamp_ms: 1_760_000_140_000,
            user_principal_name: String::from("victim5@example.invalid"),
            ip_address: String::from("203.0.113.77"),
            error_code: Some(0),
            ..EntraSignInRecord::default()
        });
        // Corporate NAT proxy: 60 distinct successful users + 6 credential fails -> dampened
        for i in 0..60 {
            records.push(EntraSignInRecord {
                timestamp_ms: 1_760_000_200_000 + i * 1_000,
                user_principal_name: format!("corp_ok{i}@example.invalid"),
                ip_address: String::from("192.0.2.50"),
                error_code: Some(0),
                ..EntraSignInRecord::default()
            });
        }
        for i in 0..6 {
            records.push(EntraSignInRecord {
                timestamp_ms: 1_760_000_260_000 + i * 1_000,
                user_principal_name: format!("corp_typo{i}@example.invalid"),
                ip_address: String::from("192.0.2.50"),
                error_code: Some(50126),
                ..EntraSignInRecord::default()
            });
        }

        let report = evaluate_entra_signin_records(&records, 1_760_000_000_000);
        assert_eq!(report.summary.benign_noise_suppressed, 100);
        assert_eq!(report.summary.spray_ips_detected, 1);
        assert_eq!(report.summary.spray_ips_compromised, 1);
        assert_eq!(report.summary.nat_proxy_dampened_ips, 1);
        assert!(report
            .signals
            .iter()
            .any(|s| s.actor_id == "203.0.113.77" && s.kind == ActivitySignalKind::RbacEscalation));
        assert!(!report.signals.iter().any(|s| s.actor_id == "192.0.2.50"));
    }

    #[test]
    fn parses_csv_with_quoted_json_arrays_and_detects_risk_travel_mfa_and_breakout() {
        let csv = concat!(
            "\u{feff}createdDateTime,userPrincipalName,ipAddress,status.errorCode,riskState,riskLevelDuringSignIn,riskEventTypes_v2,location.countryOrRegion,location.geoCoordinates.latitude,location.geoCoordinates.longitude\n",
            "2026-12-03T01:00:00Z,alice@example.invalid,203.0.113.1,0,atRisk,high,\"[\"\"unfamiliarFeatures\"\", \"\"maliciousIPAddress\"\"]\",KR,37.5665,126.9780\n",
            "2026-12-03T02:00:00Z,alice@example.invalid,198.51.100.99,0,none,none,\"[]\",US,40.7128,-74.0060\n",
            "2026-12-03T03:00:00Z,bob@example.invalid,198.51.100.20,500121,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T03:02:00Z,bob@example.invalid,198.51.100.20,500121,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T03:04:00Z,bob@example.invalid,198.51.100.20,500121,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T03:06:00Z,bob@example.invalid,198.51.100.20,0,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T04:00:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T04:01:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T04:02:00Z,carol@example.invalid,198.51.100.30,50053,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T04:03:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T04:04:00Z,carol@example.invalid,198.51.100.30,50126,none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T04:05:00Z,carol@example.invalid,198.51.100.30,0,none,none,\"[]\",KR,37.5665,126.9780\n"
        );
        let report = evaluate_entra_signin_csv(csv, 1_760_000_000_000);
        assert_eq!(report.summary.records_evaluated, 12);
        assert_eq!(report.summary.high_risk_compromises, 1);
        assert_eq!(report.summary.impossible_travel_users, 1);
        assert_eq!(report.summary.mfa_fatigue_users, 1);
        assert_eq!(report.summary.post_denial_breakout_users, 1);
        assert!(report
            .signals
            .iter()
            .any(|s| s.signal_id.starts_with("entra-impossible-travel-alice@example.invalid")));
        assert!(report
            .signals
            .iter()
            .any(|s| s.signal_id.starts_with("entra-mfa-fatigue-compromise-bob@example.invalid")));
        assert!(report
            .signals
            .iter()
            .any(|s| s.signal_id.starts_with("entra-breakout-carol@example.invalid")));
    }

    #[test]
    fn parses_graph_json_array_risk_event_types_v2_and_anonymized_ip() {
        let row = json!({
            "createdDateTime": "2026-12-03T05:00:00Z",
            "userPrincipalName": "dave@example.invalid",
            "ipAddress": "203.0.113.88",
            "status": { "errorCode": 0 },
            "riskState": "atRisk",
            "riskLevelDuringSignIn": "high",
            "riskEventTypes_v2": ["anonymizedIPAddress", "unlikelyTravel"]
        });
        let rec = parse_entra_signin_record_from_json(&row, 1_760_000_000_000);
        assert_eq!(rec.error_code, Some(0));
        assert!(rec.risk_event_types.contains(&String::from("anonymizedipaddress")));
        assert!(rec.risk_event_types.contains(&String::from("unlikelytravel")));
        let report = evaluate_entra_signin_records(&[rec], 1_760_000_000_000);
        assert_eq!(report.summary.high_risk_compromises, 1);
        assert_eq!(
            report.signals[0].kind,
            ActivitySignalKind::AnomalousOutboundExfiltration
        );
    }

    #[test]
    fn hardening_multiline_csv_simultaneous_distant_travel_dismissed_suppression_and_score_tiering() {
        // 1. Multiline quoted failureReason + simultaneous distant session (dt_ms == 0) + dismissed risk suppression
        let csv = concat!(
            "\u{feff}createdDateTime,userPrincipalName,ipAddress,status.errorCode,status.failureReason,riskState,riskLevelDuringSignIn,riskEventTypes_v2,location.countryOrRegion,location.geoCoordinates.latitude,location.geoCoordinates.longitude\n",
            "2026-12-03T10:00:00Z,simul@example.invalid,203.0.113.10,0,\"Line1\nLine2\",none,none,\"[]\",KR,37.5665,126.9780\n",
            "2026-12-03T10:00:00Z,simul@example.invalid,198.51.100.44,0,\"OK\",none,none,\"[]\",US,40.7128,-74.0060\n",
            "2026-12-03T10:05:00Z,dismissed@example.invalid,203.0.113.11,50126,\"Admin cleared\",dismissed,high,\"[\"\"maliciousIPAddress\"\"]\",US,40.7128,-74.0060\n",
            "2026-12-03T10:06:00Z,unfam@example.invalid,203.0.113.12,50126,\"Fail\",none,none,\"[\"\"unfamiliarFeatures\"\"]\",KR,37.5665,126.9780\n",
            "2026-12-03T10:07:00Z,malip@example.invalid,203.0.113.13,50126,\"Fail\",none,none,\"[\"\"maliciousIPAddress\"\"]\",US,40.7128,-74.0060\n"
        );
        let report = evaluate_entra_signin_csv(csv, 1_760_000_000_000);
        assert_eq!(report.summary.records_evaluated, 5);
        assert_eq!(report.summary.impossible_travel_users, 1);
        assert!(!report.signals.iter().any(|s| s.actor_id == "dismissed@example.invalid"));
        let unfam = report
            .signals
            .iter()
            .find(|s| s.actor_id == "unfam@example.invalid")
            .expect("unfamiliarFeatures signal");
        let malip = report
            .signals
            .iter()
            .find(|s| s.actor_id == "malip@example.invalid")
            .expect("maliciousIPAddress signal");
        assert!(malip.anomaly_score_x100 > unfam.anomaly_score_x100);
    }

    #[test]
    fn parses_defender_advanced_hunting_entra_signin_events_with_numeric_enums() {
        let row = serde_json::json!({
            "Timestamp": "2026-12-07T05:00:12.345Z",
            "AccountUpn": "hunting.user@example.invalid",
            "IPAddress": "198.51.100.42",
            "ErrorCode": 53003,
            "ConditionalAccessStatus": 1,
            "RiskState": 4,
            "RiskLevelAggregated": 3,
            "IsManaged": 0,
            "IsCompliant": 1,
            "Country": "KR",
            "Latitude": 37.5665,
            "Longitude": 126.9780,
            "Application": "Graph Explorer",
            "ApplicationId": "00000003-0000-0000-c000-000000000000",
            "ResourceDisplayName": "Microsoft Graph",
            "AuthenticationRequirement": "singleFactorAuthentication",
            "LogonType": "[\"nonInteractiveUser\"]"
        });
        let rec = parse_entra_signin_record_from_json(&row, 0);
        assert!(rec.timestamp_ms > 1_700_000_000_000);
        assert_eq!(rec.user_principal_name, "hunting.user@example.invalid");
        assert_eq!(rec.ip_address, "198.51.100.42");
        assert_eq!(rec.error_code, Some(53003));
        assert_eq!(rec.conditional_access_status, "failure");
        assert_eq!(rec.risk_state, "atrisk");
        assert_eq!(rec.risk_level_during_signin, "high");
        assert_eq!(rec.is_managed, Some(false));
        assert_eq!(rec.is_compliant, Some(true));
        assert_eq!(rec.country_or_region, "KR");
        assert_eq!(rec.app_display_name, "Graph Explorer");
        assert_eq!(rec.app_id, "00000003-0000-0000-c000-000000000000");
        assert!(rec.latitude.is_some() && rec.longitude.is_some());
    }
}
