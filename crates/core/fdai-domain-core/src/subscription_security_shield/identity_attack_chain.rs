// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Entra ID detections that need more than one poll: what is usual for an account, what happened to it
//! before, and which steps belong to the same attack.
//!
//! `IdentityHistory` keeps the sign-ins and the relevant directory changes of the last days in memory,
//! each event once, however often or late it arrives. `evaluate` returns the single findings and one
//! signal for each attack whose steps can be joined, with the steps in the order they happened.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};
use core::net::IpAddr;

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use serde_json::Value;

use super::account_creation_burst::normalize_entra_operation_name;
use super::entra_advanced_detectors::{
    attack_ua_family, evaluate_entra_advanced_signals, is_ca_not_applied, is_cross_tenant_signin,
    is_device_code_protocol, is_directory_sync_signin, is_ropc_protocol, is_script_tool_user_agent,
    is_sensitive_sp_resource, is_single_factor_auth,
};
use super::entra_app_changes::is_app_role_for_people;
use super::entra_signin_detector::{
    classify_entra_error_code, EntraSignInDetectionSummary, EntraSignInErrorClass, EntraSignInRecord,
};
use super::m365_audit_detector::{is_failed_directory_change, M365AuditRecord};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// How long events are remembered.
pub const IDENTITY_HISTORY_MS: i64 = 8 * DAY;
const MAX_SIGNINS: usize = 20_000;
const MAX_AUDITS: usize = 10_000;
const MAX_KNOWN_SOURCES: usize = 100_000;
/// Addresses remembered for one account or application, so that one that rotates them cannot fill the memory.
const MAX_SOURCES_OF_ONE: usize = 1_000;
/// Identifiers of events already seen; more than the polls of one read window can return.
const MAX_IDS: usize = 200_000;
/// Accounts that failed from an address and never got in from it, from which on it counts as an attacker's.
const GUESSED_ACCOUNTS: usize = 5;
/// An account that signed in from an address on this many earlier days usually works from there.
const ROUTINE_DAYS: usize = 3;
/// An application that used this many addresses on earlier days changes its address by design.
const ROTATING_SOURCES: usize = 4;
/// Prefix of the node every finding of one joined attack points to.
pub const IDENTITY_INCIDENT_NODE_PREFIX: &str = "entra:incident:";

/// Rules of the sign-in detector whose own time window makes them safe to run over several days.
const LONG_WINDOW_RULES: [&str; 4] = [
    "entra-sp-key-reuse-",
    "entra-proxy-pool-takeover-",
    "entra-xtenant-ropc-bypass-",
    "entra-mfa-block-then-sf-",
];
/// Findings about the way of signing in, which say nothing new about a source used every day.
const ROUTINE_RULES: [&str; 7] = [
    "entra-ropc-bypass-",
    "entra-script-ua-",
    "entra-batch-relogin-",
    "entra-sp-script-access-",
    "entra-sp-multi-app-ip-",
    "entra-cog-token-",
    "entra-single-factor-",
];

/// The network rules of the tenant, read from its named locations and Conditional Access policies.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdentityContext {
    pub trusted: Vec<String>,
    pub blocked: Vec<String>,
    pub blocked_countries: Vec<String>,
}

fn parse_ip(raw: &str) -> Option<IpAddr> {
    let s = raw.trim().trim_start_matches('[');
    let s = s.split_once(']').map_or(s, |(a, _)| a);
    s.parse().ok().or_else(|| s.rsplit_once(':').and_then(|(a, _)| a.parse().ok()))
}

fn in_range(ip: &str, range: &str) -> bool {
    let (net, len) = range.trim().split_once('/').map_or((range.trim(), None), |(n, l)| (n, l.trim().parse::<u32>().ok()));
    match (parse_ip(ip), net.trim().parse::<IpAddr>().ok()) {
        (Some(IpAddr::V4(a)), Some(IpAddr::V4(b))) => {
            let len = len.unwrap_or(32).min(32);
            len == 0 || (u32::from(a) ^ u32::from(b)) >> (32 - len) == 0
        }
        (Some(IpAddr::V6(a)), Some(IpAddr::V6(b))) => {
            let len = len.unwrap_or(128).min(128);
            len == 0 || (u128::from(a) ^ u128::from(b)) >> (128 - len) == 0
        }
        _ => false,
    }
}

fn is_internal(ip: &str) -> bool {
    match parse_ip(ip) {
        Some(IpAddr::V4(a)) => a.is_private() || a.is_loopback() || a.is_link_local(),
        Some(IpAddr::V6(a)) => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00,
        None => false,
    }
}

impl IdentityContext {
    /// `named_locations` and `policies` are the rows Microsoft Graph returns. Only a policy that is
    /// switched on, blocks, and covers all users and all applications makes an address "blocked".
    #[must_use]
    pub fn from_graph(named_locations: &[Value], policies: &[Value]) -> Self {
        let list = |v: &Value, ptr: &str| -> Vec<String> {
            v.pointer(ptr).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
        };
        let ranges = |loc: &Value| -> Vec<String> {
            loc.get("ipRanges").and_then(Value::as_array).map(|a| {
                a.iter().filter_map(|r| r.get("cidrAddress").and_then(Value::as_str).map(String::from)).collect()
            }).unwrap_or_default()
        };
        let blocked_ids: BTreeSet<String> = policies.iter().filter(|p| {
            p.get("state").and_then(Value::as_str) == Some("enabled")
                && list(p, "/grantControls/builtInControls").iter().any(|c| c.eq_ignore_ascii_case("block"))
                && list(p, "/conditions/users/includeUsers").iter().any(|u| u.eq_ignore_ascii_case("all"))
                && list(p, "/conditions/applications/includeApplications").iter().any(|a| a.eq_ignore_ascii_case("all"))
        }).flat_map(|p| list(p, "/conditions/locations/includeLocations")).collect();
        let mut out = Self::default();
        for loc in named_locations {
            if loc.get("isTrusted").and_then(Value::as_bool) == Some(true) {
                out.trusted.extend(ranges(loc));
            }
            if loc.get("id").and_then(Value::as_str).is_some_and(|id| blocked_ids.contains(id)) {
                out.blocked.extend(ranges(loc));
                out.blocked_countries.extend(list(loc, "/countriesAndRegions").iter().map(|c| c.to_ascii_uppercase()));
            }
        }
        out
    }

    fn is_trusted(&self, ip: &str) -> bool {
        is_internal(ip) || self.trusted.iter().any(|r| in_range(ip, r))
    }

    fn is_blocked(&self, r: &EntraSignInRecord) -> bool {
        self.blocked.iter().any(|b| in_range(&r.ip_address, b))
            || self.blocked_countries.iter().any(|c| c.eq_ignore_ascii_case(r.country_or_region.trim()))
    }
}

struct Seen<T> {
    rec: T,
    arrived_ms: i64,
}

/// What the last days showed, in memory only.
#[derive(Default)]
pub struct IdentityHistory {
    signins: BTreeMap<(i64, String), Seen<EntraSignInRecord>>,
    audits: BTreeMap<(i64, String), Seen<M365AuditRecord>>,
    signin_ids: BTreeMap<String, i64>,
    audit_ids: BTreeMap<String, i64>,
    /// Days with a successful sign-in, by account or application and address.
    success_days: BTreeMap<String, BTreeMap<String, BTreeSet<i64>>>,
    /// Addresses that guessed passwords. However long an attacker stays, they never become usual.
    guessing: BTreeSet<String>,
}

/// Several steps of one attack.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdentityIncident {
    pub node_id: String,
    /// Accounts, applications and addresses that took part, in lower case.
    pub members: BTreeSet<String>,
    pub first_ms: i64,
    pub last_ms: i64,
}

#[derive(Clone, Debug, Default)]
pub struct IdentityReport {
    pub signals: Vec<SecurityActivitySignal>,
    pub incidents: Vec<IdentityIncident>,
}

fn low(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

/// People choose the names of applications and may type anything as an account. Such text must not break
/// out of its quotes in an alert, fill it, or start a line of its own.
fn plain(s: &str, max: usize) -> String {
    s.trim().chars().take(max).map(|c| match c {
        '`' => '\'',
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' => ' ',
        c if c.is_control() => ' ',
        c => c,
    }).collect()
}

const NAME_CHARS: usize = 320;
const TEXT_CHARS: usize = 160;

fn plain_signin(r: &EntraSignInRecord) -> EntraSignInRecord {
    let mut r = r.clone();
    for s in [&mut r.user_principal_name, &mut r.service_principal_name, &mut r.app_id, &mut r.service_principal_id, &mut r.ip_address] {
        *s = plain(s, NAME_CHARS);
    }
    for s in [&mut r.client_app_used, &mut r.resource_display_name, &mut r.app_display_name] {
        *s = plain(s, TEXT_CHARS);
    }
    r
}

fn plain_audit(r: &M365AuditRecord) -> M365AuditRecord {
    let mut r = r.clone();
    for s in [&mut r.actor, &mut r.client_ip, &mut r.target_hint, &mut r.target_user_or_object] {
        *s = plain(s, NAME_CHARS);
    }
    r.operation = plain(&r.operation, TEXT_CHARS);
    for s in &mut r.target_names {
        *s = plain(s, NAME_CHARS);
    }
    r
}

fn is_person(r: &EntraSignInRecord) -> bool {
    r.user_principal_name.contains('@') && r.service_principal_id.trim().is_empty()
}

/// The names under which the account or application of a sign-in may appear elsewhere.
fn signin_names(r: &EntraSignInRecord) -> Vec<String> {
    let all = if is_person(r) {
        vec![low(&r.user_principal_name)]
    } else {
        vec![low(&r.service_principal_id), low(&r.app_id), low(&r.service_principal_name), low(&r.user_principal_name)]
    };
    all.into_iter().filter(|s| !s.is_empty()).collect()
}

fn class_of(r: &EntraSignInRecord) -> EntraSignInErrorClass {
    match r.error_code {
        Some(c) => classify_entra_error_code(c),
        None if r.explicit_failure => EntraSignInErrorClass::CredentialOrLockout,
        None => EntraSignInErrorClass::OtherFailure,
    }
}

fn is_success(r: &EntraSignInRecord) -> bool {
    class_of(r) == EntraSignInErrorClass::Success
}

fn is_managed(r: &EntraSignInRecord) -> bool {
    r.is_managed == Some(true) || r.is_compliant == Some(true)
}

fn is_legacy_mail(r: &EntraSignInRecord) -> bool {
    let c = low(&r.client_app_used);
    ["imap", "pop", "authenticated smtp", "smtp", "mapi", "other clients", "exchange web services", "offline address book", "autodiscover"]
        .iter()
        .any(|p| c.starts_with(p))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    Response,
    Attempt,
    Entry,
    Persistence,
    Privilege,
    Evasion,
    Impact,
    Return,
}

impl Phase {
    const fn name(self) -> &'static str {
        match self {
            Self::Response => "response",
            Self::Attempt => "attempt",
            Self::Entry => "entry",
            Self::Persistence => "persistence",
            Self::Privilege => "privilege",
            Self::Evasion => "covering up",
            Self::Impact => "damage",
            Self::Return => "return",
        }
    }
}

/// What a directory change means when an attacker makes it. `None` for changes that do not matter here.
fn step_of(op: &str, r: &M365AuditRecord) -> Option<(Phase, &'static str)> {
    let has = |parts: &[&str]| parts.iter().any(|p| op.contains(p));
    if op == "confirmaccountcompromised" || op.contains("confirm user compromised") {
        return Some((Phase::Response, "account confirmed as compromised"));
    }
    if op.starts_with("remove") && has(&["credential", "secret", "key", "password", "owner"]) || r.is_secret_removal || r.adds_no_key() || is_app_role_for_people(op) {
        return None;
    }
    if has(&["set domain authentication", "federated domain", "federation settings"]) {
        return Some((Phase::Privilege, "domain federation changed"));
    }
    if has(&["add member to role", "add scoped member to role", "add eligible member", "create role assignment"]) {
        return Some((Phase::Privilege, "administrator role given"));
    }
    if has(&["certificates and secrets management", "add application credentials", "add service principal credentials", "add service principal password", "add key credential", "add federated identity credential"]) {
        return Some((Phase::Persistence, "secret added to an application"));
    }
    if has(&["add owner to application", "add owner to service principal"]) {
        return Some((Phase::Persistence, "owner added to an application"));
    }
    if op == "consent to application" || has(&["add delegated permission grant", "add app role assignment"]) {
        return Some((Phase::Persistence, "application given access"));
    }
    if op.contains("temporary access pass") && !has(&["delete", "policy"]) {
        return Some((Phase::Persistence, "temporary access pass created"));
    }
    if has(&["registered security info", "registered all required security info", "register passwordless", "add passwordless", "changed default security info"]) {
        return Some((Phase::Persistence, "sign-in method added"));
    }
    if op == "register device" || op.contains("add registered owner to device") {
        return Some((Phase::Persistence, "device registered"));
    }
    if has(&["invite external user", "add guest user"]) {
        return Some((Phase::Persistence, "guest invited"));
    }
    if op == "add user" || op == "create user" {
        return Some((Phase::Persistence, "account created"));
    }
    if op == "enable account" {
        return Some((Phase::Persistence, "account switched on"));
    }
    if has(&["new-inboxrule", "set-inboxrule", "new-transportrule", "add-mailboxpermission"]) || (op == "set-mailbox" && r.has_forwarding_or_hide_rule) {
        return Some((Phase::Persistence, "mailbox rule or access changed"));
    }
    if op == "dismissuser" || has(&["dismiss user", "confirm user safe"]) {
        return Some((Phase::Evasion, "user risk dismissed"));
    }
    if has(&["conditional access policy", "named location", "security defaults"]) {
        return Some((Phase::Evasion, "access policy changed"));
    }
    if has(&["cross-tenant", "crosstenant", "multitenantorg", "multi-tenant organization", "b2b direct"]) {
        return Some((Phase::Evasion, "cross-tenant access changed"));
    }
    if has(&["authentication methods policy", "authorization policy", "authentication strength"]) {
        return Some((Phase::Evasion, "sign-in policy changed"));
    }
    if is_mfa_removal(op) {
        return Some((Phase::Evasion, "sign-in method removed"));
    }
    if op == "delete user" || op == "delete application" || op == "delete service principal" || op.contains("hard delete") {
        return Some((Phase::Impact, "accounts or applications deleted"));
    }
    if op == "disable account" {
        return Some((Phase::Response, "account disabled"));
    }
    if is_password_reset(op) || op.contains("update stsrefreshtokenvalidfrom") || op.contains("revoke") && op.contains("session") {
        return Some((Phase::Response, "password reset or sessions ended"));
    }
    None
}

fn is_password_reset(op: &str) -> bool {
    op.starts_with("reset user password") || op.starts_with("reset password") || op.starts_with("change user password") || op.starts_with("change password")
}

fn is_mfa_removal(op: &str) -> bool {
    ["deleted security info", "delete platform credential", "delete passwordless", "delete authentication method", "disable strong authentication"]
        .iter()
        .any(|p| op.contains(p))
}

/// Changes only an administrator can make and that weaken the tenant when an outsider makes them.
fn is_sensitive_admin_change(op: &str, phase: Phase, actor: &str, target: &str) -> bool {
    match phase {
        Phase::Privilege | Phase::Impact => true,
        Phase::Evasion => !op.starts_with("user ") && low(target) != actor,
        Phase::Persistence => op.contains("credential") || op.contains("secrets management") || op.contains("add owner") || op.contains("temporary access pass"),
        _ => false,
    }
}

#[derive(Clone)]
struct Audit<'a> {
    ts: i64,
    hot: bool,
    op: String,
    actor: String,
    phase: Phase,
    label: &'static str,
    rec: &'a M365AuditRecord,
}

impl Audit<'_> {
    fn target(&self) -> String {
        let t = low(&self.rec.target_user_or_object);
        if t.is_empty() { low(&self.rec.target_hint) } else { t }
    }
    fn target_names(&self) -> Vec<String> {
        let mut v = self.rec.target_names.clone();
        v.extend([low(&self.rec.target_user_or_object), low(&self.rec.target_hint), low(&self.rec.target_app_id)]);
        v.retain(|s| !s.is_empty());
        v.sort_unstable();
        v.dedup();
        v
    }
}

struct SignIn<'a> {
    ts: i64,
    hot: bool,
    names: Vec<String>,
    ip: String,
    routine: bool,
    /// Why a successful sign-in looks like somebody else, `None` when it does not.
    suspicious: Option<&'static str>,
    rec: &'a EntraSignInRecord,
}

impl SignIn<'_> {
    fn who(&self) -> &str {
        self.names.first().map_or("unknown", String::as_str)
    }
}

/// The best window of at most `win` milliseconds: how many distinct keys, first and last time.
fn best_window(evs: &[(i64, String)], win: i64) -> (usize, i64, i64) {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut left, mut best) = (0_usize, (0_usize, 0_i64, 0_i64));
    for right in 0..evs.len() {
        *count.entry(&evs[right].1).or_insert(0) += 1;
        while evs[right].0 - evs[left].0 > win {
            if let Some(c) = count.get_mut(evs[left].1.as_str()) {
                *c -= 1;
                if *c == 0 {
                    count.remove(evs[left].1.as_str());
                }
            }
            left += 1;
        }
        if count.len() > best.0 {
            best = (count.len(), evs[left].0, evs[right].0);
        }
    }
    best
}

fn signal(id: String, ts: i64, actor: &str, target: &str, kind: ActivitySignalKind, score: u32, detail: String) -> SecurityActivitySignal {
    SecurityActivitySignal {
        signal_id: id,
        event_time_ms: ts,
        actor_id: actor.to_string(),
        target_node_id: target.to_string(),
        kind,
        anomaly_score_x100: score,
        detail,
    }
}

impl IdentityHistory {
    #[must_use]
    pub fn len(&self) -> usize {
        self.signins.len() + self.audits.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds events in any order. An event that is already known is skipped. With `arrived_ms` the caller
    /// says when the events became known; pass `None` for a look back, whose events are not news.
    pub fn ingest(&mut self, signins: &[EntraSignInRecord], audits: &[M365AuditRecord], arrived_ms: Option<i64>, now_ms: i64) {
        let oldest = now_ms - IDENTITY_HISTORY_MS;
        for r in &signins.iter().map(plain_signin).collect::<Vec<_>>() {
            if r.timestamp_ms < oldest || r.timestamp_ms > now_ms + HOUR {
                continue;
            }
            let id = if r.event_id.trim().is_empty() {
                format!("{}|{}|{}|{:?}|{}", r.timestamp_ms, low(&r.user_principal_name), r.ip_address, r.error_code, r.app_id)
            } else {
                r.event_id.trim().to_string()
            };
            if self.signin_ids.contains_key(&id) {
                continue;
            }
            self.signin_ids.insert(id.clone(), r.timestamp_ms);
            if is_success(r) && !r.ip_address.trim().is_empty() {
                if let Some(name) = signin_names(r).into_iter().next() {
                    if self.success_days.len() < MAX_KNOWN_SOURCES || self.success_days.contains_key(&name) {
                        let known = self.success_days.entry(name).or_default();
                        let ip = r.ip_address.trim();
                        if known.len() < MAX_SOURCES_OF_ONE || known.contains_key(ip) {
                            known.entry(ip.to_string()).or_default().insert(r.timestamp_ms.div_euclid(DAY));
                        }
                    }
                }
            }
            self.signins.insert((r.timestamp_ms, id), Seen { rec: r.clone(), arrived_ms: arrived_ms.unwrap_or(r.timestamp_ms) });
        }
        for r in &audits.iter().map(plain_audit).collect::<Vec<_>>() {
            let op = normalize_entra_operation_name(&r.operation);
            if r.timestamp_ms < oldest || r.timestamp_ms > now_ms + HOUR || is_failed_directory_change(r) || step_of(&op, r).is_none() && op != "add application" {
                continue;
            }
            let id = if r.event_id.trim().is_empty() {
                format!("{}|{}|{op}|{}", r.timestamp_ms, low(&r.actor), low(&r.target_hint))
            } else {
                r.event_id.trim().to_string()
            };
            if self.audit_ids.contains_key(&id) {
                continue;
            }
            self.audit_ids.insert(id.clone(), r.timestamp_ms);
            self.audits.insert((r.timestamp_ms, id), Seen { rec: r.clone(), arrived_ms: arrived_ms.unwrap_or(r.timestamp_ms) });
        }
        self.forget(oldest);
    }

    fn forget(&mut self, oldest: i64) {
        self.signins = self.signins.split_off(&(oldest, String::new()));
        self.audits = self.audits.split_off(&(oldest, String::new()));
        if self.signins.len() > MAX_SIGNINS {
            // Ordinary successes go first: what is usual stays known through `success_days`.
            let mut surplus = self.signins.len() - MAX_SIGNINS;
            self.signins.retain(|_, s| {
                let ordinary = surplus > 0 && is_person(&s.rec) && is_success(&s.rec) && attack_ua_family(&s.rec).is_none()
                    && !is_ropc_protocol(&s.rec) && !is_legacy_mail(&s.rec) && s.rec.risk_state != "atrisk";
                surplus -= usize::from(ordinary);
                !ordinary
            });
            // Then the oldest failures: a flood of wrong passwords must not push out the sign-in that worked.
            let mut surplus = self.signins.len().saturating_sub(MAX_SIGNINS);
            self.signins.retain(|_, s| {
                let failed = surplus > 0 && !is_success(&s.rec);
                surplus -= usize::from(failed);
                !failed
            });
            while self.signins.len() > MAX_SIGNINS {
                self.signins.pop_first();
            }
        }
        while self.audits.len() > MAX_AUDITS {
            self.audits.pop_first();
        }
        // The identifiers stay until their time is over, so an evicted event is not taken for a new one.
        self.signin_ids.retain(|_, ts| *ts >= oldest);
        self.audit_ids.retain(|_, ts| *ts >= oldest);
        for ids in [&mut self.signin_ids, &mut self.audit_ids] {
            if ids.len() > MAX_IDS {
                let mut times: Vec<i64> = ids.values().copied().collect();
                let cut = times.len() - MAX_IDS;
                let (_, newest_dropped, _) = times.select_nth_unstable(cut - 1);
                let newest_dropped = *newest_dropped;
                ids.retain(|_, ts| *ts > newest_dropped);
            }
        }
        let first_day = oldest.div_euclid(DAY);
        self.success_days.retain(|_, ips| {
            ips.retain(|_, days| {
                *days = days.split_off(&first_day);
                !days.is_empty()
            });
            !ips.is_empty()
        });
        let mut failed: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut got_in: BTreeSet<(&str, &str)> = BTreeSet::new();
        for s in self.signins.values().filter(|s| is_person(&s.rec) && !s.rec.ip_address.is_empty()) {
            let (ip, who) = (s.rec.ip_address.as_str(), s.rec.user_principal_name.as_str());
            if is_success(&s.rec) {
                got_in.insert((ip, who));
            } else if class_of(&s.rec) == EntraSignInErrorClass::CredentialOrLockout {
                failed.entry(ip).or_default().insert(who);
            }
        }
        let guessing = failed.into_iter()
            .filter(|(ip, users)| {
                let missed = users.iter().filter(|u| !got_in.contains(&(*ip, **u))).count();
                let inside = got_in.range((*ip, "")..).take_while(|(i, _)| i == ip).count();
                missed >= GUESSED_ACCOUNTS && missed > inside
            })
            .map(|(ip, _)| ip.to_string()).collect();
        self.guessing = guessing;
    }

    /// Earlier days on which this account or application signed in from this address.
    fn days_before(&self, name: &str, ip: &str, ts: i64) -> usize {
        self.success_days.get(name).and_then(|m| m.get(ip)).map_or(0, |d| d.range(..ts.div_euclid(DAY)).count())
    }

    fn is_routine(&self, name: &str, ip: &str, ts: i64) -> bool {
        !self.guessing.contains(ip) && self.days_before(name, ip, ts) >= ROUTINE_DAYS
    }

    fn view(&self, ctx: &IdentityContext, fresh_since: i64) -> (Vec<SignIn<'_>>, Vec<Audit<'_>>) {
        let signins = self.signins.iter().map(|((ts, _), s)| {
            let names = signin_names(&s.rec);
            let ip = s.rec.ip_address.trim().to_string();
            let who = names.first().cloned().unwrap_or_default();
            let routine = self.is_routine(&who, &ip, *ts);
            let mut out = SignIn { ts: *ts, hot: s.arrived_ms.max(*ts) >= fresh_since, names, ip, routine, suspicious: None, rec: &s.rec };
            if is_person(&s.rec) && is_success(&s.rec) && !routine && !ctx.is_trusted(&out.ip) && !is_directory_sync_signin(&s.rec) {
                out.suspicious = self.why_suspicious(&out, &who);
            }
            out
        }).collect();
        let audits = self.audits.iter().filter_map(|((ts, _), s)| {
            let op = normalize_entra_operation_name(&s.rec.operation);
            let (phase, label) = step_of(&op, &s.rec)?;
            Some(Audit { ts: *ts, hot: s.arrived_ms.max(*ts) >= fresh_since, op, actor: low(&s.rec.actor), phase, label, rec: &s.rec })
        }).collect();
        (signins, audits)
    }

    fn why_suspicious(&self, s: &SignIn<'_>, who: &str) -> Option<&'static str> {
        let r = s.rec;
        if matches!(r.risk_state.as_str(), "atrisk" | "confirmedcompromised") || matches!(r.risk_level_during_signin.as_str(), "high" | "critical") {
            Some("sign-in rated as risky by Entra ID")
        } else if is_ropc_protocol(r) && is_cross_tenant_signin(r) && is_ca_not_applied(r) {
            Some("password-only sign-in into another tenant")
        } else if is_ropc_protocol(r) {
            Some("password-only sign-in without MFA")
        } else if is_script_tool_user_agent(&r.user_agent) {
            Some("sign-in by a script")
        } else if is_legacy_mail(r) && is_single_factor_auth(r) {
            Some("password-only sign-in through an old mail protocol")
        } else if is_device_code_protocol(r) && !is_managed(r) {
            // Command line users sign in this way every day; a place the account never used is not usual.
            let known = self.success_days.get(who)?;
            (known.len() > 1 && self.days_before(who, &s.ip, s.ts) == 0).then_some("device code sign-in from a new address")
        } else {
            None
        }
    }

    /// Findings whose newest step became known at or after `now_ms - fresh_ms`.
    #[must_use]
    pub fn evaluate(&self, ctx: &IdentityContext, now_ms: i64, fresh_ms: i64) -> IdentityReport {
        let fresh_since = now_ms - fresh_ms;
        let (signins, audits) = self.view(ctx, fresh_since);
        let mut out: Vec<SecurityActivitySignal> = Vec::new();

        let hot_times: BTreeSet<i64> = signins.iter().filter(|s| s.hot).map(|s| s.ts).collect();
        let records: Vec<EntraSignInRecord> = signins.iter().map(|s| s.rec.clone()).collect();
        out.extend(
            evaluate_entra_advanced_signals(&records, now_ms, &mut EntraSignInDetectionSummary::default())
                .into_iter()
                .filter(|s| hot_times.contains(&s.event_time_ms) && LONG_WINDOW_RULES.iter().any(|p| s.signal_id.starts_with(p))),
        );
        self.signin_rules(ctx, &signins, &mut out);
        self.audit_rules(ctx, &signins, &audits, &mut out);
        let incidents = join_steps(ctx, &signins, &audits, &mut out);
        IdentityReport { signals: out, incidents }
    }

    /// Completes the findings of one poll: adds those that need the history, removes what is daily routine,
    /// keeps each finding once and points the parts of a joined attack to that attack.
    pub fn refine(&self, ctx: &IdentityContext, signals: &mut Vec<SecurityActivitySignal>, now_ms: i64, fresh_ms: i64) {
        let report = self.evaluate(ctx, now_ms, fresh_ms);
        signals.extend(report.signals);
        self.drop_routine(signals, now_ms);
        self.lower_own_new_apps(signals);
        let mut best: BTreeMap<String, u32> = BTreeMap::new();
        for s in signals.iter() {
            let b = best.entry(s.signal_id.clone()).or_insert(0);
            *b = (*b).max(s.anomaly_score_x100);
        }
        signals.retain(|s| {
            let keep = best.get(&s.signal_id) == Some(&s.anomaly_score_x100);
            if keep {
                best.remove(&s.signal_id);
            }
            keep
        });
        attach_to_incidents(signals, &report.incidents);
    }

    fn signin_rules(&self, ctx: &IdentityContext, signins: &[SignIn<'_>], out: &mut Vec<SecurityActivitySignal>) {
        let push = |out: &mut Vec<SecurityActivitySignal>, id: String, s: &SignIn<'_>, score, detail| {
            out.push(signal(id, s.ts, s.who(), "entra:tenant", ActivitySignalKind::RbacEscalation, score, detail));
        };

        // One tool, several accounts, several addresses within an hour.
        let mut by_tool: BTreeMap<&str, Vec<&SignIn<'_>>> = BTreeMap::new();
        for s in signins.iter().filter(|s| s.suspicious.is_some()) {
            if let Some(fam) = attack_ua_family(s.rec) {
                by_tool.entry(fam).or_default().push(s);
            }
        }
        for (fam, evs) in by_tool {
            let users: Vec<(i64, String)> = evs.iter().map(|s| (s.ts, s.who().to_string())).collect();
            let (n, first, last) = best_window(&users, HOUR);
            let within: Vec<&&SignIn<'_>> = evs.iter().filter(|s| (first..=last).contains(&s.ts)).collect();
            let ips: BTreeSet<&str> = within.iter().map(|s| s.ip.as_str()).collect();
            if n >= 3 && ips.len() >= 2 && within.iter().any(|s| s.hot) {
                out.push(signal(format!("entra-account-cluster-{fam}-{first}"), last, &format!("tool:{fam}"), "entra:tenant",
                    ActivitySignalKind::RbacEscalation, 645,
                    format!("COMPROMISE: the same tool (`{fam}`) signed in to {n} accounts from {} addresses within an hour without MFA", ips.len())));
            }
        }

        // Tokens for services that hold secrets or data.
        let mut tokens: BTreeMap<(String, i64), (i64, bool, BTreeSet<String>)> = BTreeMap::new();
        for s in signins.iter().filter(|s| s.suspicious.is_some()) {
            let res = low(&s.rec.resource_display_name);
            if is_sensitive_sp_resource(s.rec) && !res.contains("resource manager") && !res.contains("management.azure")
                && (is_ropc_protocol(s.rec) || is_script_tool_user_agent(&s.rec.user_agent))
            {
                let e = tokens.entry((s.who().to_string(), s.ts.div_euclid(DAY))).or_default();
                *e = (e.0.max(s.ts), e.1 || s.hot, std::mem::take(&mut e.2));
                e.2.insert(s.rec.resource_display_name.trim().to_string());
            }
        }
        for ((who, day), (ts, hot, res)) in tokens {
            if hot {
                out.push(signal(format!("entra-sensitive-token-{who}-{day}"), ts, &who, "entra:tenant", ActivitySignalKind::RbacEscalation, 610,
                    format!("Token for a sensitive service issued to a script after a password-only sign-in of `{who}` ({})", res.into_iter().collect::<Vec<_>>().join(", "))));
            }
        }

        // Addresses that tried many accounts, or were used on an account later confirmed as stolen.
        let mut failed: BTreeMap<&str, BTreeMap<String, i64>> = BTreeMap::new();
        let mut later_ok: BTreeSet<(&str, String)> = BTreeSet::new();
        let mut ok_users: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for s in signins {
            match class_of(s.rec) {
                EntraSignInErrorClass::CredentialOrLockout if is_person(s.rec) => {
                    failed.entry(&s.ip).or_default().entry(s.who().to_string()).or_insert(s.ts);
                }
                EntraSignInErrorClass::Success => {
                    ok_users.entry(&s.ip).or_default().insert(s.who().to_string());
                    if failed.get(s.ip.as_str()).is_some_and(|f| f.contains_key(s.who())) {
                        later_ok.insert((&s.ip, s.who().to_string()));
                    }
                }
                _ => {}
            }
        }
        for s in signins.iter().filter(|s| s.hot && !s.ip.is_empty() && is_success(s.rec)) {
            if ctx.is_blocked(s.rec) {
                push(out, format!("entra-blocked-address-success-{}-{}", s.who(), s.ts), s, 650,
                    format!("COMPROMISE: `{}` signed in from `{}` although the access policy blocks this place", s.who(), s.ip));
            }
            if s.routine || ctx.is_trusted(&s.ip) {
                continue;
            }
            if let Some(f) = failed.get(s.ip.as_str()) {
                let tried: Vec<i64> = f.iter().filter(|(u, _)| !later_ok.contains(&(s.ip.as_str(), (*u).clone()))).map(|(_, t)| *t).collect();
                let good = ok_users.get(s.ip.as_str()).map_or(0, BTreeSet::len);
                if tried.iter().filter(|t| **t < s.ts).count() >= 5 && good * 2 <= tried.len() {
                    push(out, format!("entra-attacker-ip-return-{}-{}", s.who(), s.ts), s, 645,
                        format!("COMPROMISE: `{}` signed in from `{}`, the address that had tried the passwords of {} accounts before", s.who(), s.ip, tried.len()));
                }
            }
            if is_legacy_mail(s.rec) && is_single_factor_auth(s.rec) && is_person(s.rec) {
                push(out, format!("entra-legacy-auth-success-{}-{}", s.who(), s.ts.div_euclid(DAY)), s, 590,
                    format!("`{}` signed in with only a password through an old mail protocol (`{}`) from `{}`", s.who(), s.rec.client_app_used, s.ip));
            }
            if !is_person(s.rec) && s.rec.managed_identity_type.trim().is_empty() {
                self.new_application_source(s, signins, out);
            }
        }
    }

    /// An application with a steady address signs in from another one with another secret.
    fn new_application_source(&self, s: &SignIn<'_>, signins: &[SignIn<'_>], out: &mut Vec<SecurityActivitySignal>) {
        let Some(sources) = self.success_days.get(s.who()) else { return };
        let day = s.ts.div_euclid(DAY);
        let earlier = sources.iter().filter(|(ip, d)| ip.as_str() != s.ip && d.range(..day).next().is_some()).count();
        let steady = sources.iter().any(|(ip, _)| ip.as_str() != s.ip && self.is_routine(s.who(), ip, s.ts));
        if !steady || earlier >= ROTATING_SOURCES || self.days_before(s.who(), &s.ip, s.ts) > 0 {
            return;
        }
        let key = low(&s.rec.sp_credential_key_id);
        let known_key = !key.is_empty() && signins.iter().any(|o| o.ts < s.ts && o.who() == s.who() && o.ip != s.ip && low(&o.rec.sp_credential_key_id) == key);
        let script = attack_ua_family(s.rec).is_some();
        // The same secret from two places is `entra-sp-key-reuse-`, which already covers it.
        if known_key || (key.is_empty() && !script) {
            return;
        }
        out.push(signal(format!("entra-sp-new-source-{}-{}-{day}", s.who(), s.ip), s.ts, s.who(), &format!("entra:service-principal:{}", s.who()),
            ActivitySignalKind::RbacEscalation, if script { 640 } else { 560 },
            format!("Application `{}` signed in from the new address `{}` with a secret it had not used before", s.rec.user_principal_name, s.ip)));
    }

    fn audit_rules(&self, ctx: &IdentityContext, signins: &[SignIn<'_>], audits: &[Audit<'_>], out: &mut Vec<SecurityActivitySignal>) {
        // Many accounts changed by one actor.
        let mut enables: BTreeMap<&str, Vec<(i64, String)>> = BTreeMap::new();
        let mut removals: BTreeMap<&str, Vec<(i64, String)>> = BTreeMap::new();
        for a in audits.iter().filter(|a| !a.rec.initiator_is_sync_service) {
            if a.op == "enable account" {
                enables.entry(&a.actor).or_default().push((a.ts, a.target()));
            } else if is_mfa_removal(&a.op) && a.target() != a.actor && !a.op.starts_with("user ") {
                removals.entry(&a.actor).or_default().push((a.ts, a.target()));
            }
        }
        let hot_in = |first: i64, last: i64| audits.iter().any(|a| a.hot && (first..=last).contains(&a.ts));
        for (actor, evs) in enables {
            let (n, first, last) = best_window(&evs, HOUR);
            if n >= 10 && hot_in(first, last) {
                out.push(signal(format!("entra-mass-account-enable-{actor}-{first}"), last, actor, "entra:users", ActivitySignalKind::RbacEscalation, 600,
                    format!("`{actor}` switched on {n} accounts within an hour")));
            }
        }
        for (actor, evs) in removals {
            let (n, first, last) = best_window(&evs, HOUR);
            if n >= if actor.contains('@') { 5 } else { 3 } && hot_in(first, last) {
                out.push(signal(format!("entra-mfa-removal-burst-{actor}-{first}"), last, actor, "entra:auth-methods", ActivitySignalKind::RbacEscalation, 655,
                    format!("`{actor}` removed the sign-in methods of {n} users within an hour")));
            }
        }

        // What happened to one account, in order.
        for (i, a) in audits.iter().enumerate().filter(|(_, a)| a.hot) {
            let target = a.target();
            let before = || audits[..i].iter().rev().filter(|b| b.target() == target);
            let trusted_ip = ctx.is_trusted(&a.rec.client_ip);
            if a.label == "user risk dismissed" {
                let open = before().find(|b| b.op == "confirmaccountcompromised" || b.op.contains("confirm user compromised") || is_password_reset(&b.op));
                if open.is_some_and(|b| !is_password_reset(&b.op)) {
                    out.push(signal(format!("entra-compromised-dismissed-{target}-{}", a.ts), a.ts, &a.actor, &target, ActivitySignalKind::RbacEscalation, 640,
                        format!("The risk of `{target}` was dismissed by `{}` although the account was confirmed as compromised and its password was not reset", a.actor)));
                }
            }
            if a.op == "enable account" {
                let disabled = before().find(|b| b.op == "disable account" || is_password_reset(&b.op));
                if let Some(d) = disabled.filter(|b| b.op == "disable account") {
                    let bad = before().any(|b| b.op == "confirmaccountcompromised" || b.op.contains("confirm user compromised"))
                        || signins.iter().any(|s| s.suspicious.is_some() && s.ts <= d.ts && s.who() == target);
                    if bad {
                        out.push(signal(format!("entra-contained-account-enabled-{target}-{}", a.ts), a.ts, &a.actor, &target, ActivitySignalKind::RbacEscalation, 650,
                            format!("`{target}`, disabled after signs of an attack, was switched on again by `{}` without a new password", a.actor)));
                    }
                }
            }
            if a.label == "secret added to an application" {
                let names = a.target_names();
                let same = |b: &&Audit<'_>| b.target_names().iter().any(|n| names.contains(n));
                let owner = audits[..i].iter().rev().filter(same).find(|b| b.label == "owner added to an application" && a.ts - b.ts <= 7 * DAY);
                let own_app = |ts: i64| self.audits.values().any(|s| {
                    normalize_entra_operation_name(&s.rec.operation) == "add application" && (ts - s.rec.timestamp_ms).abs() <= DAY
                        && [low(&s.rec.target_hint), low(&s.rec.target_app_id)].iter().any(|n| !n.is_empty() && names.contains(n))
                });
                if owner.is_some_and(|o| (o.actor == a.actor || o.target_names().contains(&a.actor)) && !own_app(o.ts)) {
                    out.push(signal(format!("entra-owner-then-secret-{}-{}", a.actor, a.ts), a.ts, &a.actor, "entra:applications", ActivitySignalKind::RbacEscalation, 645,
                        format!("`{}` became owner of the application `{}` and then added a secret to it", a.actor, a.rec.target_hint)));
                }
            }
            if a.label == "domain federation changed" {
                out.push(signal(format!("entra-domain-federation-{}-{}", a.actor, a.ts), a.ts, &a.actor, "entra:domains", ActivitySignalKind::RbacEscalation, 665,
                    format!("`{}` changed how the domain `{}` signs in; whoever controls the new setting can sign in as any user of it", a.actor, a.rec.target_hint)));
            }
            if a.label == "sign-in policy changed" {
                out.push(signal(format!("entra-auth-policy-{}-{}", a.actor, a.ts), a.ts, &a.actor, "entra:conditional-access", ActivitySignalKind::PolicyExemptionOrBypassRegistered, 570,
                    format!("`{}` changed a tenant-wide sign-in policy (`{}`)", a.actor, a.rec.operation)));
            }
            let person = a.actor.contains('@');
            if person && !trusted_ip && parse_ip(&a.rec.client_ip).is_some() && !self.is_routine(&a.actor, a.rec.client_ip.trim(), a.ts)
                && is_sensitive_admin_change(&a.op, a.phase, &a.actor, &target)
                && !ctx.trusted.is_empty()
            {
                out.push(signal(format!("entra-admin-off-network-{}-{}-{}", a.actor, a.rec.client_ip, a.ts.div_euclid(DAY)), a.ts, &a.actor, "entra:tenant", ActivitySignalKind::RbacEscalation, 605,
                    format!("`{}` made a sensitive directory change (`{}`) from `{}`, outside the company network", a.actor, a.rec.operation, a.rec.client_ip)));
            }
            if a.phase == Phase::Persistence && person && !trusted_ip {
                let entry = signins.iter().rev().find(|s| s.suspicious.is_some() && s.who() == a.actor && (0..=DAY).contains(&(a.ts - s.ts)));
                let settled = |since: i64| audits[..i].iter().any(|b| b.ts > since && is_password_reset(&b.op) && b.target() == a.actor);
                if let Some(s) = entry.filter(|s| !settled(s.ts)) {
                    out.push(signal(format!("entra-persistence-after-signin-{}-{}", a.actor, a.ts), a.ts, &a.actor, "entra:tenant", ActivitySignalKind::RbacEscalation, 680,
                        format!("COMPROMISE: after a {} from `{}`, `{}` kept a way back in: {} (`{}`)", s.suspicious.unwrap_or("suspicious sign-in"), s.ip, a.actor, a.label, a.rec.target_hint)));
                }
            }
        }

        // The attacker is back although the account was dealt with.
        for s in signins.iter().filter(|s| s.hot && is_person(s.rec) && is_success(s.rec) && !s.routine && !ctx.is_trusted(&s.ip)) {
            let who = s.who();
            let Some(resp) = audits.iter().rev().find(|a| a.ts < s.ts && a.phase == Phase::Response && a.target() == who && a.actor != who) else { continue };
            let earlier: Vec<&SignIn<'_>> = signins.iter().filter(|o| o.ts < resp.ts && o.who() == who && o.suspicious.is_some()).collect();
            let confirmed = audits.iter().any(|a| a.ts <= resp.ts && a.target() == who && a.op.contains("confirm") && a.op.contains("compromised"));
            if (s.suspicious.is_some() && (confirmed || !earlier.is_empty())) || earlier.iter().any(|o| o.ip == s.ip) {
                out.push(signal(format!("entra-return-after-response-{who}-{}", s.ts), s.ts, who, "entra:tenant", ActivitySignalKind::RbacEscalation, 695,
                    format!("COMPROMISE: `{who}` signed in from `{}` in the attacker's way again after the response ({})", s.ip, resp.label)));
            }
        }
    }

    /// Removes findings about the way of signing in when every recent sign-in came from a place the account
    /// or application has used on several earlier days.
    /// The first secret and owner of an application its creator just made belong to setting it up. They stay
    /// on record without an alert; after a suspicious sign-in they still are a step of the attack.
    fn lower_own_new_apps(&self, signals: &mut [SecurityActivitySignal]) {
        for s in signals.iter_mut().filter(|s| ["entra-app-cred-", "ual-entra-cred-", "cloud-iam-sig-"].iter().any(|p| s.signal_id.starts_with(p))) {
            if self.is_own_new_app(&s.actor_id, s.event_time_ms) {
                s.anomaly_score_x100 = s.anomaly_score_x100.min(450);
            }
        }
    }

    /// Whether all that the actor changed at this moment belongs to an application they had made
    /// themselves within a day before: part of setting it up.
    #[must_use]
    pub fn is_own_new_app(&self, actor: &str, at_ms: i64) -> bool {
        let actor = low(actor);
        let mine = |from: i64, to: i64| self.audits.range((from, String::new())..(to, String::new())).map(|(_, a)| &a.rec).filter(|r| low(&r.actor) == actor);
        let mut changes = mine(at_ms, at_ms + 1).filter(|r| !low(&r.operation).starts_with("add application")).peekable();
        changes.peek().is_some()
            && changes.all(|c| !c.target_hint.trim().is_empty() && mine(at_ms - DAY, at_ms)
                .any(|r| matches!(low(&r.operation).trim(), "add application" | "add service principal") && low(&r.target_hint) == low(&c.target_hint)))
    }

    /// Why a sign-in is daily work, or `None` when it is not known as such: it is the directory
    /// synchronisation, which Microsoft lets sign in with a password, or the same address as on earlier days.
    #[must_use]
    pub fn daily_work(&self, rec: &EntraSignInRecord) -> Option<DailyWork> {
        if is_directory_sync_signin(rec) {
            return Some(DailyWork::DirectorySync);
        }
        let ip = rec.ip_address.trim();
        signin_names(rec).first().is_some_and(|n| self.is_routine(n, ip, rec.timestamp_ms)).then_some(DailyWork::SameAddress)
    }

    pub fn drop_routine(&self, signals: &mut Vec<SecurityActivitySignal>, now_ms: i64) {
        let recent: Vec<(Vec<String>, String, bool)> = self.signins.range((now_ms - DAY / 2, String::new())..).filter(|(_, s)| is_success(&s.rec)).map(|((ts, _), s)| {
            let names = signin_names(&s.rec);
            let ip = s.rec.ip_address.trim().to_string();
            let routine = names.first().is_some_and(|n| self.is_routine(n, &ip, *ts)) || is_directory_sync_signin(&s.rec);
            (names, ip, routine)
        }).collect();
        signals.retain(|s| {
            if !ROUTINE_RULES.iter().any(|p| s.signal_id.starts_with(p)) {
                return true;
            }
            let actor = low(&s.actor_id);
            let ip = actor.strip_prefix("ip:");
            let mut mine = recent.iter().filter(|(names, addr, _)| ip.map_or_else(|| names.contains(&actor), |i| i == addr)).peekable();
            mine.peek().is_none() || mine.any(|(_, _, routine)| !routine)
        });
    }
}

/// Why a sign-in is daily work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DailyWork {
    DirectorySync,
    SameAddress,
}

/// Points every finding about a member of a joined attack to that attack, so that they become one case.
pub fn attach_to_incidents(signals: &mut [SecurityActivitySignal], incidents: &[IdentityIncident]) {
    for s in signals.iter_mut().filter(|s| s.signal_id.starts_with("entra-") || s.signal_id.starts_with("ual-") || s.signal_id.starts_with("cloud-iam-sig-")) {
        let actor = low(&s.actor_id);
        let actor = actor.strip_prefix("ip:").unwrap_or(&actor);
        let target = low(&s.target_node_id);
        let hit = incidents.iter().find(|i| {
            (i.first_ms - HOUR..=i.last_ms + HOUR).contains(&s.event_time_ms) && (i.members.contains(actor) || i.members.contains(&target))
        });
        if let Some(i) = hit {
            s.target_node_id = i.node_id.clone();
        }
    }
}

#[derive(Clone)]
struct Step {
    ts: i64,
    last: i64,
    phase: Phase,
    label: String,
    who: String,
    count: usize,
    hot: bool,
}

#[derive(Default)]
struct Chain {
    root: String,
    steps: Vec<Step>,
    members: BTreeSet<String>,
}

#[derive(Default)]
struct Chains {
    all: Vec<Chain>,
    /// Account, application or address, the attack it belongs to and since when.
    tainted: BTreeMap<String, (usize, i64)>,
    /// Accounts that were dealt with, and when.
    settled: BTreeMap<String, i64>,
}

impl Chains {
    fn of(&self, name: &str) -> Option<usize> {
        self.tainted.get(name).map(|(i, _)| *i)
    }

    /// The attack a set of names belongs to; attacks that meet become one.
    fn join(&mut self, names: &[String], create: bool) -> Option<usize> {
        let mut found: Vec<usize> = names.iter().filter_map(|n| self.of(n)).collect();
        found.sort_unstable();
        found.dedup();
        let Some((&keep, rest)) = found.split_first() else {
            if !create {
                return None;
            }
            self.all.push(Chain { root: names.first().cloned().unwrap_or_default(), ..Chain::default() });
            return Some(self.all.len() - 1);
        };
        for &other in rest {
            let moved = std::mem::take(&mut self.all[other]);
            self.all[keep].steps.extend(moved.steps);
            self.all[keep].members.extend(moved.members);
            for v in self.tainted.values_mut().filter(|v| v.0 == other) {
                v.0 = keep;
            }
        }
        Some(keep)
    }

    fn taint(&mut self, i: usize, name: &str, ts: i64) {
        if !name.is_empty() {
            self.tainted.entry(name.to_string()).or_insert((i, ts));
            self.settled.remove(name);
            self.all[i].members.insert(name.to_string());
        }
    }

    fn step(&mut self, i: usize, ts: i64, phase: Phase, label: &str, who: &str, hot: bool) {
        let steps = &mut self.all[i].steps;
        if let Some(s) = steps.iter_mut().rev().take(3).find(|s| s.phase == phase && s.label == label && s.who == who) {
            s.last = s.last.max(ts);
            s.count += 1;
            s.hot |= hot;
        } else {
            steps.push(Step { ts, last: ts, phase, label: label.to_string(), who: who.to_string(), count: 1, hot });
        }
    }
}

/// Walks through all events in time order and follows the attacker from account to application to account.
fn join_steps(ctx: &IdentityContext, signins: &[SignIn<'_>], audits: &[Audit<'_>], out: &mut Vec<SecurityActivitySignal>) -> Vec<IdentityIncident> {
    let mut c = Chains::default();
    // Addresses many people normally sign in from never carry suspicion on.
    let mut people: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for s in signins.iter().filter(|s| is_success(s.rec) && s.suspicious.is_none()) {
        people.entry(&s.ip).or_default().insert(s.who());
    }
    let shared = |ip: &str| ip.is_empty() || ctx.is_trusted(ip) || people.get(ip).is_some_and(|p| p.len() >= 5);

    let mut order: Vec<(i64, u8, usize)> = signins.iter().enumerate().map(|(i, s)| (s.ts, 0, i)).collect();
    order.extend(audits.iter().enumerate().map(|(i, a)| (a.ts, 1, i)));
    order.sort_unstable();
    for (ts, table, i) in order {
        if table == 0 {
            let s = &signins[i];
            if s.routine || !is_success(s.rec) {
                continue;
            }
            let bad_ip = !shared(&s.ip) && c.of(&s.ip).is_some();
            let given = !is_person(s.rec) && s.names.iter().any(|n| c.of(n).is_some());
            if s.suspicious.is_none() && !bad_ip && !given {
                continue;
            }
            let mut keys = s.names.clone();
            if !shared(&s.ip) {
                keys.push(s.ip.clone());
            }
            let fresh = !keys.iter().any(|k| c.of(k).is_some());
            let Some(n) = c.join(&keys, true) else { continue };
            if fresh {
                attempts_before(&mut c, n, s, signins);
            }
            let back = s.names.iter().any(|x| c.settled.contains_key(x));
            let (phase, label) = if back {
                (Phase::Return, "signed in again after the response")
            } else if !is_person(s.rec) {
                (Phase::Entry, "application signed in from a new address")
            } else {
                (Phase::Entry, s.suspicious.unwrap_or("signed in from the attacker's address"))
            };
            c.step(n, ts, phase, label, s.who(), s.hot);
            for k in &keys {
                c.taint(n, k, ts);
            }
        } else {
            let a = &audits[i];
            let ip = a.rec.client_ip.trim();
            let names = a.target_names();
            let by_attacker = (c.of(&a.actor).is_some() && !c.settled.contains_key(&a.actor) && !ctx.is_trusted(ip)
                && !signins.iter().any(|s| s.routine && s.ip == ip && s.who() == a.actor))
                || (!shared(ip) && c.of(ip).is_some());
            if by_attacker {
                let Some(n) = c.join(&[a.actor.clone(), ip.to_string()], false) else { continue };
                let (phase, label) = match (a.phase, a.label) {
                    // Done by the attacker, a password reset takes an account over instead of saving it.
                    (Phase::Response, "password reset or sessions ended") => (Phase::Persistence, "password of an account reset"),
                    (Phase::Response, _) => (Phase::Impact, "account disabled"),
                    other => other,
                };
                c.step(n, ts, phase, label, &a.actor, a.hot);
                c.taint(n, &a.actor, ts);
                let hands_on = matches!(label, "secret added to an application" | "owner added to an application" | "administrator role given"
                    | "account created" | "guest invited" | "temporary access pass created" | "password of an account reset" | "account switched on");
                if hands_on {
                    // Names of roles are targets too, but not something an attacker signs in with.
                    for t in names.iter().filter(|t| !t.contains("administrator") && !t.starts_with("role")) {
                        c.taint(n, t, ts);
                    }
                }
            } else if a.phase == Phase::Response {
                for t in &names {
                    if let Some(n) = c.of(t) {
                        if !c.settled.contains_key(t) {
                            c.step(n, ts, Phase::Response, a.label, t, a.hot);
                        }
                        if !a.op.contains("compromised") {
                            c.settled.insert(t.clone(), ts);
                        }
                        break;
                    }
                }
            }
        }
    }

    let mut incidents = Vec::new();
    for ch in c.all.iter_mut().filter(|ch| !ch.steps.is_empty()) {
        ch.steps.sort_by_key(|s| (s.ts, s.phase));
        let phases: BTreeSet<Phase> = ch.steps.iter().map(|s| s.phase).filter(|p| *p != Phase::Response).collect();
        let hot = ch.steps.iter().any(|s| s.hot && s.phase != Phase::Response);
        if phases.len() < 2 || !hot {
            continue;
        }
        let first = ch.steps[0].ts;
        let last = ch.steps.iter().map(|s| s.last).max().unwrap_or(first);
        let entry = ch.steps.iter().find(|s| s.phase == Phase::Entry).map_or(first, |s| s.ts);
        let node = format!("{IDENTITY_INCIDENT_NODE_PREFIX}{}:{}", ch.root, entry.div_euclid(DAY));
        let severe = phases.iter().any(|p| *p >= Phase::Privilege) || phases.len() >= 3;
        let text: Vec<String> = ch.steps.iter().enumerate().map(|(n, s)| {
            let times = if s.count > 1 { format!(" x{}", s.count) } else { String::new() };
            format!("{}) {} [{}] {}{times} (`{}`)", n + 1, clock(s.ts), s.phase.name(), s.label, s.who)
        }).collect();
        out.push(signal(format!("entra-identity-incident-{}-{}", ch.root, entry.div_euclid(DAY)), last, &ch.root, &node,
            ActivitySignalKind::RbacEscalation, if severe { 850 } else { 720 },
            format!("{} steps of one attack on `{}`: {}", ch.steps.len(), ch.root, text.join("; "))));
        incidents.push(IdentityIncident { node_id: node, members: ch.members.clone(), first_ms: first, last_ms: last });
    }
    incidents
}

/// Password attempts and MFA prompts of the two days before the attacker came in.
fn attempts_before(c: &mut Chains, n: usize, s: &SignIn<'_>, signins: &[SignIn<'_>]) {
    let since = s.ts - 2 * DAY;
    let tried = |o: &&SignIn<'_>| o.ts >= since && o.ts < s.ts && is_person(o.rec) && attack_ua_family(o.rec).is_some();
    let mut ips: BTreeSet<&str> = [s.ip.as_str()].into();
    let mut stopped: Vec<&SignIn<'_>> = Vec::new();
    for o in signins.iter().filter(tried).filter(|o| o.who() == s.who()) {
        ips.insert(&o.ip);
        if matches!(class_of(o.rec), EntraSignInErrorClass::MfaChallengeRequired | EntraSignInErrorClass::MfaDenied | EntraSignInErrorClass::ConditionalAccessBlocked) {
            stopped.push(o);
        }
    }
    let wrong: Vec<&SignIn<'_>> = signins.iter().filter(tried)
        .filter(|o| class_of(o.rec) == EntraSignInErrorClass::CredentialOrLockout).collect();
    if let Some(hit) = wrong.iter().find(|o| ips.contains(o.ip.as_str()) || o.who() == s.who()) {
        // The rest of the same wave: attempts by the same kind of tool around that time.
        let wave: Vec<&&SignIn<'_>> = wrong.iter().filter(|o| (o.ts - hit.ts).abs() <= HOUR).collect();
        let users: BTreeSet<&str> = wave.iter().map(|o| o.who()).collect();
        let first = wave.iter().map(|o| o.ts).min().unwrap_or(hit.ts);
        c.step(n, first, Phase::Attempt, &format!("wrong passwords for {} accounts", users.len()), &hit.ip, wave.iter().any(|o| o.hot));
    }
    for o in stopped {
        c.step(n, o.ts, Phase::Attempt, "right password, stopped by MFA or policy", o.who(), o.hot);
    }
}

/// The Korean text of a joined attack, made from the English one. Its words come from a fixed list.
#[must_use]
pub fn identity_story_ko(detail: &str) -> String {
    const WORDS: [(&str, &str); 48] = [
        ("[response]", "[대응]"), ("[attempt]", "[시도]"), ("[entry]", "[침입]"), ("[persistence]", "[거점 확보]"),
        ("[privilege]", "[권한 상승]"), ("[covering up]", "[흔적 숨김]"), ("[damage]", "[피해]"), ("[return]", "[재침입]"),
        ("account confirmed as compromised", "계정 침해 확정"),
        ("domain federation changed", "도메인 연합 설정 변경"),
        ("administrator role given", "관리자 역할 부여"),
        ("secret added to an application", "앱에 비밀값 추가"),
        ("owner added to an application", "앱에 소유자 추가"),
        ("application given access", "앱에 권한 동의"),
        ("temporary access pass created", "임시 액세스 패스 발급"),
        ("sign-in method added", "인증 수단 추가"),
        ("device registered", "기기 등록"),
        ("guest invited", "게스트 초대"),
        ("account created", "계정 생성"),
        ("account switched on", "계정 다시 켜기"),
        ("mailbox rule or access changed", "메일함 규칙이나 권한 변경"),
        ("user risk dismissed", "사용자 위험 표시 해제"),
        ("cross-tenant access changed", "다른 조직과의 접근 설정 변경"),
        ("sign-in policy changed", "로그인 정책 변경"),
        ("access policy changed", "액세스 정책 변경"),
        ("sign-in method removed", "인증 수단 삭제"),
        ("accounts or applications deleted", "계정이나 앱 삭제"),
        ("account disabled", "계정 사용 중지"),
        ("password reset or sessions ended", "암호 재설정이나 세션 종료"),
        ("password of an account reset", "계정 암호 재설정"),
        ("application signed in from a new address", "앱이 처음 보는 주소에서 로그인"),
        ("signed in again after the response", "대응 뒤 다시 로그인"),
        ("signed in from the attacker's address", "공격자 주소에서 로그인"),
        ("sign-in rated as risky by Entra ID", "Entra ID가 위험하다고 판정한 로그인"),
        ("password-only sign-in into another tenant", "암호만으로 다른 조직에 로그인"),
        ("password-only sign-in without MFA", "MFA 없이 암호만으로 로그인"),
        ("password-only sign-in through an old mail protocol", "오래된 메일 방식으로 암호만 써서 로그인"),
        ("sign-in by a script", "스크립트 로그인"),
        ("right password, stopped by MFA or policy", "맞는 암호를 넣었지만 MFA나 정책이 막음"),
        ("sign-in from an address the policies block", "정책이 막는 주소에서 로그인"),
        ("sign-in with a device code", "기기 코드로 로그인"),
        ("suspicious sign-in", "의심스러운 로그인"),
        ("wrong passwords for ", "잘못된 암호를 넣은 계정 수 "),
        (" accounts (", " ("),
        (" steps of one attack on ", "단계로 이어진 공격, 대상 "),
        (" x2 ", " 2회 "), (" x3 ", " 3회 "), (" x4 ", " 4회 "),
    ];
    WORDS.iter().fold(detail.to_string(), |text, (en, ko)| text.replace(en, ko))
}

/// `MM-DD HH:MM` in UTC.
fn clock(ms: i64) -> String {
    let z = ms.div_euclid(DAY) + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let min = ms.rem_euclid(DAY) / MINUTE;
    format!("{m:02}-{d:02} {:02}:{:02}", min / 60, min % 60)
}

#[cfg(test)]
#[path = "identity_attack_chain_tests.rs"]
mod tests;
