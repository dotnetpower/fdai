// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The few values of a record that a judgement needs, kept for as long as Azure keeps its own.
//!
//! Repeated acts of one identity on one resource are one fact per day, so a job that reads a key every
//! minute costs as much room as one that reads it once.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::access::AccessExplanation;
use super::operations::{classify_operation, subject_of, Act};
use crate::subscription_security_shield::mandatory_monitoring::MandatoryArmEvent;

pub const DAY_MS: i64 = 86_400_000;
/// Azure keeps the Activity Log for 90 days; an older fact could not be checked any more.
pub const KEEP_MS: i64 = 90 * DAY_MS;
const MAX_FACTS: usize = 8_000;
const MAX_USERS: usize = 8_000;
const MAX_NETWORKS_PER_USER: usize = 12;
/// A user who was seen on fewer days than this has little history.
const LITTLE_HISTORY_DAYS: u16 = 5;
/// So many identities have to know a network before it counts as the way out of a company.
const SHARED_BY: usize = 4;
/// The networks of users have to be collected for this long before a new one means anything.
const NETWORK_BASELINE_MS: i64 = 14 * DAY_MS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    User,
    /// Application or managed identity.
    Application,
    /// A service of Microsoft that acts for the customer.
    AzureService,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Actor {
    /// Entra object ID when the record has it, otherwise the name; lowercase.
    pub id: String,
    pub name: String,
    pub kind: ActorKind,
}

#[must_use]
pub fn is_guid(s: &str) -> bool {
    s.len() == 36 && s.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
}

impl Actor {
    #[must_use]
    pub fn new(name: &str, object_id: &str) -> Self {
        let (name, object_id) = (name.trim(), object_id.trim());
        let lower = name.to_ascii_lowercase();
        let kind = if name.contains('@') {
            ActorKind::User
        } else if is_guid(name) {
            ActorKind::Application
        } else if lower.starts_with("microsoft.") || lower.starts_with("azure ") {
            ActorKind::AzureService
        } else {
            ActorKind::Unknown
        };
        let id = if object_id.is_empty() { lower } else { object_id.to_ascii_lowercase() };
        Self { id, name: name.to_string(), kind }
    }

    #[must_use]
    pub fn is_known(&self) -> bool {
        !self.id.is_empty() && !self.id.contains("[redacted")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Succeeded,
    /// Azure answered that the identity has no right to do it.
    Refused,
    /// It ended with another error, for example because the resource was busy or gone.
    Failed,
    /// Azure accepted it and never wrote how it ended.
    Unconfirmed,
}

impl Outcome {
    #[must_use]
    pub fn took_effect(self) -> bool {
        matches!(self, Self::Succeeded | Self::Unconfirmed)
    }
}

/// One kind of act of one identity on one resource on one day.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub act: Act,
    pub outcome: Outcome,
    pub actor: Actor,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ip: String,
    /// The resource as in [`subject_of`].
    pub resource: String,
    pub subscription: String,
    pub operation: String,
    /// Source code as in [`super::SourceCoverage::source`].
    pub source: String,
    pub first_ms: i64,
    pub last_ms: i64,
    pub count: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<AccessExplanation>,
}

/// FNV-1a: only has to be stable and to tell apart.
pub(super) fn stable_id(text: &str) -> String {
    let hash = |seed: u64| text.bytes().fold(seed, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{:016x}{:016x}", hash(0xcbf2_9ce4_8422_2325), hash(0x9e37_79b9_7f4a_7c15))
}

impl Fact {
    #[must_use]
    pub fn new(act: Act, source: &str, at_ms: i64) -> Self {
        Self {
            act,
            outcome: Outcome::Succeeded,
            actor: Actor::default(),
            ip: String::new(),
            resource: String::new(),
            subscription: String::new(),
            operation: String::new(),
            source: source.to_string(),
            first_ms: at_ms,
            last_ms: at_ms,
            count: 1,
            values: BTreeMap::new(),
            access: None,
        }
    }

    #[must_use]
    pub fn value(&self, key: &str) -> &str {
        self.values.get(key).map_or("", String::as_str)
    }

    /// A successful request with a key, not with an Entra identity.
    #[must_use]
    pub fn is_use_of_a_key(&self) -> bool {
        self.act == Act::KeyUsed && self.outcome.took_effect() && self.operation != OPERATION_REQUEST_WITH_IDENTITY
    }

    /// ID of the evidence that this fact belongs to. Uses of a key name nobody, so each address counts
    /// as one evidence.
    #[must_use]
    pub fn evidence_id(&self) -> String {
        let who = if self.actor.id.is_empty() { &self.ip } else { &self.actor.id };
        stable_id(&format!("{}|{}|{:?}|{who}|{}", self.source, self.operation, self.outcome, self.resource))
    }

    /// Facts with the same key are one. A replaced key or a given role stays a fact of its own,
    /// because its exact time decides.
    fn key(&self) -> String {
        let exact = self.source != "publishing" && !matches!(self.act, Act::SecretRead | Act::KeyUsed | Act::RemoteCommand | Act::AccessIssued | Act::AccessEnded | Act::ResourceDeleted);
        let time = if exact { self.first_ms } else { self.first_ms.div_euclid(DAY_MS) };
        format!("{:?}|{:?}|{}|{}|{}|{}|{time}|{}", self.act, self.outcome, self.actor.id, self.ip, self.resource, self.operation, self.value("slot"))
    }
}

pub use crate::subscription_security_shield::mandatory_monitoring::extended_control_rules::{
    REQ_ACCESS_SECONDS, REQ_ENFORCEMENT_MODE, REQ_ERROR_CODE, REQ_KEY_NAME, REQ_LOCAL_AUTH_OFF, REQ_POLICY_EFFECT,
};

/// Source code of the Activity Log.
pub const SOURCE_ACTIVITY_LOG: &str = "activity_log";
/// Source code of the audit log of a Key Vault.
pub const SOURCE_KEY_VAULT: &str = "key_vault";
/// Source code of facts that a look at the resource itself shows.
pub const SOURCE_RESOURCE_READ: &str = "resource_read";
/// Requests to a service with one of its keys, and with an Entra identity.
pub const OPERATION_REQUEST_WITH_KEY: &str = "request_with_key";
pub const OPERATION_REQUEST_WITH_IDENTITY: &str = "request_with_identity";

/// Reduces an Activity Log event. `None` when nothing follows from it.
#[must_use]
pub fn fact_from_activity(ev: &MandatoryArmEvent) -> Option<Fact> {
    let status = ev.status.trim().to_ascii_lowercase();
    let scalar = |key: &str| ev.request_scalars.get(key).map_or("", |v| v.trim());
    let outcome = match status.as_str() {
        "start" | "started" | "accept" | "accepted" | "inprogress" | "in_progress" | "running" | "submitted" | "canceled" | "cancelled" => return None,
        "denied" | "forbidden" | "unauthorized" => Outcome::Refused,
        "failed" | "failure" => match scalar(REQ_ERROR_CODE).to_ascii_lowercase().as_str() {
            "forbidden" | "unauthorized" | "403" | "401" | "authorizationfailed" => Outcome::Refused,
            _ => Outcome::Failed,
        },
        "successnotconfirmed" => Outcome::Unconfirmed,
        _ => Outcome::Succeeded,
    };
    let operation = ev.operation.trim().to_ascii_lowercase();
    let mut act = classify_operation(&operation).or_else(|| {
        // Turning keys off ends every exposure of them.
        (operation == "microsoft.storage/storageaccounts/write" && ev.allow_shared_key_access == Some(false)).then_some(Act::SecretReplaced)
    })?;
    let mut fact = Fact::new(act, SOURCE_ACTIVITY_LOG, ev.timestamp_ms);
    let mut put = |key: &str, value: &str| {
        if !value.trim().is_empty() {
            fact.values.insert(key.to_string(), value.trim().to_ascii_lowercase());
        }
    };
    match act {
        Act::SecretReplaced if ev.allow_shared_key_access == Some(false) => put("slot", "off"),
        Act::SecretReplaced => match super::operations::key_slot(scalar(REQ_KEY_NAME)) {
            Some(slot) => put("slot", &slot.to_string()),
            None => put("named", scalar(REQ_KEY_NAME)),
        },
        Act::AccessIssued => put("seconds", scalar(REQ_ACCESS_SECONDS)),
        Act::RoleGranted => {
            put("principal", &ev.target_principal_id);
            put("role", &ev.role_definition);
        }
        Act::AiAccountCreated => {
            if scalar(REQ_LOCAL_AUTH_OFF).eq_ignore_ascii_case("true") && !ev.is_new_resource {
                act = Act::SecretReplaced;
                put("slot", "off");
            } else if !ev.is_new_resource {
                return None;
            }
        }
        Act::PolicyWeakened => {
            let (mode, effect) = (scalar(REQ_ENFORCEMENT_MODE).to_ascii_lowercase(), scalar(REQ_POLICY_EFFECT).to_ascii_lowercase());
            let removed = operation.ends_with("/delete") || operation.ends_with("policyexemptions/write");
            // A new assignment, or a new definition, takes nothing away.
            if ev.is_new_resource && !removed {
                return None;
            }
            let is_weaker = (!mode.is_empty() && mode != "default") || matches!(effect.as_str(), "audit" | "auditifnotexists" | "disabled");
            // A write that keeps blocking is no weakening. One without its request may be.
            if !removed && !is_weaker && (!mode.is_empty() || !effect.is_empty()) {
                return None;
            }
            put("change", if removed { "removed" } else if is_weaker { "weakened" } else { "not_recorded" });
            put("mode", &mode);
            put("effect", &effect);
        }
        Act::PublishingAccess if ev.allow_basic_auth != Some(true) => return None,
        Act::AddressBlocked => {
            if !ev.nsg_access.eq_ignore_ascii_case("deny") || !ev.nsg_direction.eq_ignore_ascii_case("inbound") {
                return None;
            }
            let mut from = ev.nsg_source_prefixes.clone();
            from.push(ev.nsg_source_prefix.clone());
            from.retain(|p| !p.trim().is_empty());
            put("addresses", &from.join(","));
        }
        _ => {}
    }
    fact.act = act;
    fact.outcome = outcome;
    fact.actor = Actor::new(&ev.caller, &ev.caller_object_id);
    fact.ip = clean_ip(&ev.caller_ip);
    fact.resource = subject_of(&ev.resource_id);
    fact.subscription = ev.subscription_id.trim().to_ascii_lowercase();
    fact.operation = operation;
    Some(fact)
}

fn clean_ip(ip: &str) -> String {
    let ip = ip.trim();
    let v4_with_port = ip.matches(':').count() == 1;
    let ip = if v4_with_port { ip.split(':').next().unwrap_or(ip) } else { ip };
    if matches!(ip, "0.0.0.0" | "::" | "-") { String::new() } else { ip.to_ascii_lowercase() }
}

/// Some services write only the first three numbers of an address into their logs.
#[must_use]
pub fn is_masked(ip: &str) -> bool {
    ip.trim().ends_with(".***")
}

/// The address as a value; the hidden part of a masked one is `0`.
#[must_use]
pub fn address_of(ip: &str) -> Option<core::net::IpAddr> {
    let ip = ip.trim();
    ip.strip_suffix(".***").map_or_else(|| ip.parse().ok(), |start| format!("{start}.0").parse().ok())
}

/// The network of an address: `/24` for IPv4 and `/64` for IPv6. Addresses of one place change.
#[must_use]
pub fn network_of(ip: &str) -> Option<String> {
    use core::net::IpAddr;
    match address_of(ip)? {
        IpAddr::V4(a) => {
            let [x, y, z, _] = a.octets();
            Some(format!("{x}.{y}.{z}.0/24"))
        }
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => network_of(&v4.to_string()),
            None => {
                let s = a.segments();
                Some(format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3]))
            }
        },
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct SeenNetwork {
    first_day: i64,
    last_day: i64,
    days: u16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    carrier: String,
}

impl SeenNetwork {
    /// Seen on at least three days before `day`. Days are counted, not listed: the days up to now
    /// minus those since `day` at most.
    fn is_usual_before(&self, day: i64) -> bool {
        self.first_day < day && i64::from(self.days) - (self.last_day - day + 1).max(0) >= 3
    }
}

/// Who works from which network, looked up by network. Judging asks this for every record.
pub(super) struct NetworkUsers<'a>(BTreeMap<&'a str, Vec<&'a SeenNetwork>>);

impl NetworkUsers<'_> {
    /// Many identities work from this network as a rule, as they do behind the way out of a company.
    pub(super) fn is_shared(&self, ip: &str, at_ms: i64) -> bool {
        let day = at_ms.div_euclid(DAY_MS);
        network_of(ip)
            .and_then(|n| self.0.get(n.as_str()))
            .is_some_and(|seen| seen.iter().filter(|s| s.is_usual_before(day)).take(SHARED_BY).count() >= SHARED_BY)
    }
}

/// A successful sign-in of a person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PersonSignIn {
    pub at_ms: i64,
    pub user: String,
    pub user_id: String,
    pub ip: String,
    /// Number of the network operator, when the record has it.
    pub carrier: String,
    pub country: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FactStore {
    facts: BTreeMap<String, Fact>,
    /// `name -> object ID`, because some records carry only one of them.
    aliases: BTreeMap<String, String>,
    /// `identity -> network -> when it was seen`.
    networks: BTreeMap<String, BTreeMap<String, SeenNetwork>>,
    pub looked_back_to_ms: i64,
    networks_since_ms: i64,
    /// Facts were dropped because there were too many.
    pub dropped: bool,
}

impl FactStore {
    pub fn facts(&self) -> impl Iterator<Item = &Fact> {
        self.facts.values()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.facts.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.facts.is_empty()
    }

    /// The object ID that belongs to a name, or the name itself.
    #[must_use]
    pub fn identity(&self, name_or_id: &str) -> String {
        let key = name_or_id.trim().to_ascii_lowercase();
        self.aliases.get(&key).cloned().unwrap_or(key)
    }

    fn learn_name(&mut self, name: &str, id: &str) -> bool {
        let (name, id) = (name.trim().to_ascii_lowercase(), id.trim().to_ascii_lowercase());
        if name.is_empty() || !is_guid(&id) || name == id || self.aliases.contains_key(&name) {
            return false;
        }
        self.aliases.insert(name.clone(), id.clone());
        // What was noted under the name belongs to the same identity.
        if let Some(seen) = self.networks.remove(&name) {
            self.networks.entry(id.clone()).or_default().extend(seen);
        }
        let renamed: Vec<String> = self.facts.iter().filter(|(_, f)| f.actor.id == name).map(|(k, _)| k.clone()).collect();
        for key in renamed {
            if let Some(mut fact) = self.facts.remove(&key) {
                fact.actor.id.clone_from(&id);
                self.insert(fact);
            }
        }
        true
    }

    /// Takes a fact in. Order and repetition do not matter: the caller sees to it that one record is
    /// given once. Returns `false` when nothing changed.
    pub fn add(&mut self, mut fact: Fact, now_ms: i64) -> bool {
        if fact.last_ms < now_ms.saturating_sub(KEEP_MS) {
            return false;
        }
        self.learn_name(&fact.actor.name.clone(), &fact.actor.id.clone());
        fact.actor.id = self.identity(&fact.actor.id);
        self.note_network(&fact.actor.id.clone(), &fact.ip.clone(), "", fact.last_ms, fact.outcome.took_effect());
        self.insert(fact);
        true
    }

    fn insert(&mut self, fact: Fact) {
        match self.facts.entry(fact.key()) {
            std::collections::btree_map::Entry::Vacant(v) => {
                v.insert(fact);
            }
            std::collections::btree_map::Entry::Occupied(mut o) => {
                let old = o.get_mut();
                old.count = old.count.saturating_add(fact.count);
                if fact.last_ms >= old.last_ms {
                    old.last_ms = fact.last_ms;
                    old.values.extend(fact.values);
                }
                old.first_ms = old.first_ms.min(fact.first_ms);
                old.access = fact.access.or(old.access.take());
            }
        }
    }

    /// Takes back the fact of a record that a more complete copy replaces. Repeated acts of a day are
    /// one fact, so for those only the count of the copy is dropped.
    pub fn replace(&mut self, earlier: &Fact, better: Option<Fact>, now_ms: i64) {
        let mut earlier = earlier.clone();
        earlier.actor.id = self.identity(&earlier.actor.id);
        let known = self.facts.remove(&earlier.key());
        match (known, better) {
            (Some(mut old), Some(mut fact)) if old.count > 1 => {
                old.count -= fact.count.min(old.count - 1);
                self.insert(old);
                fact.count = fact.count.max(1);
                self.add(fact, now_ms);
            }
            (Some(mut old), None) if old.count > 1 => {
                old.count -= 1;
                self.insert(old);
            }
            (_, Some(fact)) => {
                self.add(fact, now_ms);
            }
            _ => {}
        }
    }

    /// Takes a fact in unless it, or a later act like it, is known. For logs that are read with an
    /// overlap and whose records have no identity of their own.
    pub fn add_later(&mut self, fact: Fact, now_ms: i64) -> bool {
        let mut own = fact.clone();
        own.actor.id = self.identity(&own.actor.id);
        !self.facts.get(&own.key()).is_some_and(|f| f.last_ms >= fact.last_ms) && self.add(fact, now_ms)
    }

    /// Whether an act like this one is known.
    #[must_use]
    pub fn has(&self, fact: &Fact) -> bool {
        let mut fact = fact.clone();
        fact.actor.id = self.identity(&fact.actor.id);
        self.facts.contains_key(&fact.key())
    }

    /// Puts a fact in the place of an earlier one about the same day, for logs that are read by day.
    pub fn set(&mut self, mut fact: Fact, now_ms: i64) {
        fact.actor.id = self.identity(&fact.actor.id);
        self.facts.remove(&fact.key());
        self.add(fact, now_ms);
    }

    /// Adds which identity an act was about, when the record names only the resource.
    pub fn name_principal(&mut self, resource: &str, principal: &str) {
        for f in self.facts.values_mut().filter(|f| f.act == Act::CredentialAdded && f.resource.starts_with(resource) && f.value("principal").is_empty()) {
            f.values.insert(String::from("principal"), principal.trim().to_ascii_lowercase());
        }
    }

    /// Keeps the explanation why an act was allowed.
    pub fn explain(&mut self, actor: &str, operation: &str, resource: &str, access: &AccessExplanation) {
        let actor = self.identity(actor);
        for f in self.facts.values_mut().filter(|f| f.actor.id == actor && f.operation == operation && f.resource == resource && f.access.is_none()) {
            f.access = Some(access.clone());
        }
    }

    /// Notes from where an identity works, also when the act itself is of no interest.
    /// `true` when that was not known yet.
    pub fn observe_address(&mut self, name: &str, object_id: &str, ip: &str, at_ms: i64) -> bool {
        let learned = self.learn_name(name, object_id);
        let id = self.identity(if object_id.trim().is_empty() { name } else { object_id });
        self.note_network(&id, &clean_ip(ip), "", at_ms, true) || learned
    }

    fn note_network(&mut self, id: &str, ip: &str, carrier: &str, at_ms: i64, succeeded: bool) -> bool {
        let Some(network) = network_of(ip).filter(|_| succeeded && !id.is_empty()) else { return false };
        if self.networks_since_ms == 0 || at_ms < self.networks_since_ms {
            self.networks_since_ms = at_ms;
        }
        if self.networks.len() >= MAX_USERS && !self.networks.contains_key(id) {
            let first_loss = !self.dropped;
            self.dropped = true;
            return first_loss;
        }
        let day = at_ms.div_euclid(DAY_MS);
        let known = self.networks.entry(id.to_string()).or_default();
        if known.len() >= MAX_NETWORKS_PER_USER && !known.contains_key(&network) {
            if let Some(oldest) = known.iter().min_by_key(|(_, s)| s.last_day).map(|(k, _)| k.clone()) {
                known.remove(&oldest);
            }
        }
        let before = known.get(&network).cloned();
        let seen = known.entry(network).or_insert_with(|| SeenNetwork { first_day: day, last_day: day, days: 1, carrier: String::new() });
        if day > seen.last_day {
            seen.last_day = day;
            seen.days = seen.days.saturating_add(1);
        } else if day < seen.first_day {
            seen.first_day = day;
            seen.days = seen.days.saturating_add(1);
        }
        if seen.carrier.is_empty() {
            seen.carrier = carrier.to_string();
        }
        before.as_ref() != Some(&*seen)
    }

    /// The identity was seen in this network on at least three days before that of the act.
    #[must_use]
    pub fn is_usual_network(&self, id: &str, ip: &str, at_ms: i64) -> bool {
        let day = at_ms.div_euclid(DAY_MS);
        network_of(ip)
            .and_then(|n| self.networks.get(id)?.get(&n))
            .is_some_and(|s| s.is_usual_before(day))
    }

    pub(super) fn network_users(&self) -> NetworkUsers<'_> {
        let mut by_network: BTreeMap<&str, Vec<&SeenNetwork>> = BTreeMap::new();
        for (network, seen) in self.networks.values().flatten() {
            by_network.entry(network).or_default().push(seen);
        }
        NetworkUsers(by_network)
    }

    /// The network was still used by the identity on two or more days after the act.
    #[must_use]
    pub fn network_became_usual(&self, id: &str, ip: &str, at_ms: i64) -> bool {
        let day = at_ms.div_euclid(DAY_MS);
        network_of(ip).and_then(|n| self.networks.get(id)?.get(&n)).is_some_and(|s| s.last_day >= day + 5 && s.days >= 4)
    }

    /// Takes a successful sign-in of a person in, and says when it comes from a network and a carrier
    /// that are new for someone with little history. Whoever has much history is judged elsewhere, by
    /// travel, device, and risk.
    pub fn observe_sign_in(&mut self, s: &PersonSignIn, now_ms: i64) -> bool {
        self.learn_name(&s.user, &s.user_id);
        let id = self.identity(if s.user_id.trim().is_empty() { &s.user } else { &s.user_id });
        let ip = clean_ip(&s.ip);
        let mature = self.networks_since_ms > 0 && s.at_ms - self.networks_since_ms >= NETWORK_BASELINE_MS;
        let known = self.networks.get(&id);
        let days: BTreeSet<i64> = known.into_iter().flat_map(|k| k.values()).flat_map(|n| [n.first_day, n.last_day]).collect();
        let most = known.into_iter().flat_map(|k| k.values()).map(|n| n.days).max().unwrap_or(0);
        let days_known = most.max(u16::try_from(days.len()).unwrap_or(u16::MAX));
        let network = network_of(&ip);
        let is_new = network.as_ref().is_some_and(|n| known.is_none_or(|k| !k.contains_key(n)));
        let same_carrier = !s.carrier.is_empty() && known.into_iter().flat_map(|k| k.values()).any(|n| n.carrier == s.carrier);
        let unfamiliar = mature && is_new && !same_carrier && days_known > 0 && days_known < LITTLE_HISTORY_DAYS;
        self.note_network(&id, &ip, &s.carrier, s.at_ms, true);
        if !unfamiliar || s.at_ms < now_ms.saturating_sub(KEEP_MS) {
            return false;
        }
        let mut fact = Fact::new(Act::UnfamiliarSignIn, "entra_sign_ins", s.at_ms);
        fact.actor = Actor { id, name: s.user.trim().to_string(), kind: ActorKind::User };
        fact.ip = ip;
        fact.values.insert(String::from("days_known"), days_known.to_string());
        for (key, value) in [("carrier", &s.carrier), ("country", &s.country)] {
            if !value.is_empty() {
                fact.values.insert(key.to_string(), value.clone());
            }
        }
        self.insert(fact);
        true
    }

    /// Drops what is too old or, when there is too much, what matters least.
    pub fn prune(&mut self, now_ms: i64) {
        let cutoff = now_ms.saturating_sub(KEEP_MS);
        self.facts.retain(|_, f| f.last_ms >= cutoff);
        self.looked_back_to_ms = self.looked_back_to_ms.max(cutoff);
        let cutoff_day = cutoff.div_euclid(DAY_MS);
        for known in self.networks.values_mut() {
            known.retain(|_, s| s.last_day >= cutoff_day);
        }
        self.networks.retain(|_, k| !k.is_empty());
        if self.facts.len() > MAX_FACTS {
            // Uses of a key are the most numerous and the least telling, then the oldest records.
            let mut order: Vec<(bool, i64, String)> = self.facts.iter().map(|(k, f)| (f.act != Act::KeyUsed, f.last_ms, k.clone())).collect();
            order.sort();
            for (_, _, key) in order.into_iter().take(self.facts.len() - MAX_FACTS) {
                self.facts.remove(&key);
            }
            self.dropped = true;
        }
        let used: BTreeSet<&String> = self.facts.values().map(|f| &f.actor.id).chain(self.networks.keys()).collect();
        self.aliases.retain(|_, id| used.contains(id));
    }
}
