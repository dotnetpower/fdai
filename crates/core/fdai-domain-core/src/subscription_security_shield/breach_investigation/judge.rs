// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Turns facts into cases with a verdict, its reasons, and what was done about it.

use std::collections::{BTreeMap, BTreeSet};

use super::access::promises_only_reading;
use super::facts::{address_of, is_masked, network_of, stable_id, Actor, ActorKind, Fact, FactStore, NetworkUsers, Outcome, DAY_MS, OPERATION_REQUEST_WITH_IDENTITY, SOURCE_KEY_VAULT, SOURCE_RESOURCE_READ};
use super::operations::{replacement_of, Act, Replacement};
use super::present::{group_incidents, priority_of};
use super::{
    AccessState, Case, Certainty, Correction, EvidencePointer, NormalReason, Priority, Reason, Remediation, RemediationState,
    RemediationStep, StepNote, Topic, Verdict,
};
use crate::subscription_security_shield::mandatory_monitoring::{contains_ci, MandatoryMonitoringPolicy};

const HOUR_MS: i64 = 3_600_000;
/// Acts this long before the first sign of a compromise still belong to it.
const SUSPICION_LEAD_MS: i64 = HOUR_MS;
/// How long after a read the first use of the key by a stranger is linked to it.
const FIRST_USE_MS: i64 = 72 * HOUR_MS;
/// A right given this shortly before many reads was probably given for them.
const FRESH_GRANT_MS: i64 = 7 * DAY_MS;
/// A role changed this shortly before the act explains why the act was possible.
const ROLE_CHANGE_MS: i64 = 30 * DAY_MS;
/// An open step is reminded of once after this time.
const OVERDUE_MS: i64 = DAY_MS;
/// An address that this many identities use is a shared way out, not one attacker.
const SHARED_ADDRESS: usize = 3;
pub const DEFAULT_BULK_READS: usize = 10;
const MAX_CASES: usize = 3_000;
const MAX_NORMAL_CASES: usize = 500;
const MAX_HISTORY: usize = 20;
const MAX_IPS: usize = 10;
const MAX_EVIDENCE: usize = 50;

/// What the judgement needs besides the facts.
#[derive(Clone, Debug)]
pub struct JudgeContext<'a> {
    pub now_ms: i64,
    /// The policy as people configured it. Learned addresses must not be in it, because an attacker
    /// would become usual by being there.
    pub policy: &'a MandatoryMonitoringPolicy,
    /// Networks of the company, as address ranges.
    pub office_ranges: &'a [String],
    /// Resources whose own request log was read, lowercase. Of every other one it is unknown whether
    /// its keys were used.
    pub request_logs: &'a BTreeSet<String>,
    pub sees_entra_changes: bool,
    /// `resource ID -> (still exists, when that was read)`.
    pub exists: &'a BTreeMap<String, (bool, i64)>,
}

/// Something that people should hear of once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowUp {
    pub case_id: String,
    pub code: &'static str,
    pub at_ms: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Judgement {
    pub cases: Vec<Case>,
    pub follow_ups: Vec<FollowUp>,
    /// Cases were left out because there were too many.
    pub shortened: bool,
}

#[derive(Clone, Debug)]
struct Suspicion {
    since_ms: i64,
    proven: bool,
    reason: Reason,
}

struct Judge<'a> {
    store: &'a FactStore,
    ctx: &'a JudgeContext<'a>,
    facts: Vec<&'a Fact>,
    by_act: BTreeMap<Act, Vec<&'a Fact>>,
    by_evidence: BTreeMap<String, Vec<&'a Fact>>,
    by_ip: BTreeMap<&'a str, Vec<&'a Fact>>,
    network_users: NetworkUsers<'a>,
    suspects: BTreeMap<String, Suspicion>,
}

struct Assessment {
    verdict: Verdict,
    certainty: Certainty,
    normal: Option<NormalReason>,
    reasons: Vec<Reason>,
    unknowns: BTreeSet<String>,
}

/// Judges all facts. `previous` are the cases of the last judgement; what they said differently is
/// kept as a correction.
#[must_use]
pub fn judge(store: &FactStore, ctx: &JudgeContext<'_>, previous: &[Case]) -> Judgement {
    let facts: Vec<&Fact> = store.facts().collect();
    let mut by_act: BTreeMap<Act, Vec<&Fact>> = BTreeMap::new();
    let mut by_evidence: BTreeMap<String, Vec<&Fact>> = BTreeMap::new();
    let mut by_ip: BTreeMap<&str, Vec<&Fact>> = BTreeMap::new();
    for f in &facts {
        by_act.entry(f.act).or_default().push(f);
        if !f.ip.is_empty() {
            by_ip.entry(&f.ip).or_default().push(f);
        }
        by_evidence.entry(f.evidence_id()).or_default().push(f);
    }
    for list in by_act.values_mut() {
        list.sort_by_key(|f| f.first_ms);
    }
    let mut j = Judge { store, ctx, facts, by_act, by_evidence, by_ip, network_users: store.network_users(), suspects: BTreeMap::new() };
    j.find_suspects();
    let mut cases = Vec::new();
    j.secret_cases(&mut cases);
    j.temporary_access_cases(&mut cases);
    j.role_cases(&mut cases);
    j.ai_account_cases(&mut cases);
    j.plain_cases(&mut cases);
    j.credential_cases(&mut cases);
    j.bulk_cases(&mut cases);
    j.countermeasure_cases(&mut cases);
    finish(cases, ctx.now_ms, previous)
}

fn case_id(topic: Topic, actor: &str, resource: &str) -> String {
    stable_id(&format!("{topic:?}|{actor}|{resource}"))
}

fn step(code: &str, state: RemediationState, basis: &str) -> RemediationStep {
    RemediationStep { code: code.to_string(), state, done_at_ms: None, done_by: String::new(), basis: basis.to_string(), evidence: Vec::new(), entered: StepNote::default(), guide: None }
}

fn done(code: &str, by: &Fact) -> RemediationStep {
    RemediationStep {
        code: code.to_string(),
        state: RemediationState::Done,
        done_at_ms: Some(by.last_ms),
        done_by: by.actor.id.clone(),
        basis: String::from(match by.act {
            _ if by.source == SOURCE_RESOURCE_READ => "resource_read",
            Act::ResourceDeleted => "resource_deleted",
            _ => "activity_record",
        }),
        evidence: vec![by.evidence_id()],
        entered: StepNote::default(),
        guide: None,
    }
}

/// `Done` only when every step is proven.
fn sum_up(steps: Vec<RemediationStep>) -> Remediation {
    let has = |s: RemediationState| steps.iter().any(|x| x.state == s);
    let state = if steps.is_empty() {
        RemediationState::NotNeeded
    } else if steps.iter().all(|x| x.state == RemediationState::Done) {
        RemediationState::Done
    } else if has(RemediationState::Done) {
        RemediationState::Partial
    } else if has(RemediationState::Open) {
        RemediationState::Open
    } else {
        RemediationState::Unknown
    };
    Remediation { state, steps }
}

/// Whether `ip` lies in a range such as `198.51.100.0/24`, or equals an address.
fn in_range(ip: &str, range: &str) -> bool {
    use core::net::IpAddr;
    let (net, len) = range.trim().split_once('/').map_or((range.trim(), None), |(n, l)| (n, l.trim().parse::<u32>().ok()));
    match (address_of(ip), net.parse::<IpAddr>()) {
        (Some(IpAddr::V4(a)), Ok(IpAddr::V4(b))) => {
            let len = len.unwrap_or(32).min(32);
            len == 0 || (u32::from(a) ^ u32::from(b)) >> (32 - len) == 0
        }
        (Some(IpAddr::V6(a)), Ok(IpAddr::V6(b))) => {
            let len = len.unwrap_or(128).min(128);
            len == 0 || (u128::from(a) ^ u128::from(b)) >> (128 - len) == 0
        }
        _ => false,
    }
}

fn is_private(ip: &str) -> bool {
    use core::net::IpAddr;
    match address_of(ip) {
        Some(IpAddr::V4(a)) => a.is_private() || a.is_loopback() || a.is_link_local(),
        Some(IpAddr::V6(a)) => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00,
        None => false,
    }
}

impl<'a> Judge<'a> {
    fn of(&self, act: Act) -> &[&'a Fact] {
        self.by_act.get(&act).map_or(&[], Vec::as_slice)
    }

    fn is_office(&self, ip: &str) -> bool {
        is_private(ip) || self.ctx.office_ranges.iter().chain(&self.ctx.policy.azure_internal_ip_cidrs).any(|r| in_range(ip, r))
    }

    /// The identity works from this address as a rule.
    fn is_usual(&self, actor: &Actor, ip: &str, at_ms: i64) -> bool {
        if ip.is_empty() {
            return false;
        }
        let configured = [&actor.id, &actor.name].iter().any(|n| {
            self.ctx.policy.known_ips_by_actor.iter().any(|(who, ips)| who.eq_ignore_ascii_case(n) && ips.iter().any(|k| in_range(ip, k)))
        });
        configured || self.store.is_usual_network(&actor.id, ip, at_ms)
    }

    fn registered(&self, list: &[String], actor: &Actor) -> bool {
        contains_ci(list, &actor.id) || contains_ci(list, &actor.name)
    }

    /// People registered this identity for this kind of work.
    fn registered_for(&self, act: Act, actor: &Actor) -> Option<NormalReason> {
        let p = self.ctx.policy;
        if self.registered(&p.cicd_principals, actor) {
            return Some(NormalReason::Automation);
        }
        match act {
            Act::SecretRead if self.registered(&p.allowed_key_callers, actor) || self.registered(&p.allowed_observer_principals, actor) => Some(NormalReason::Automation),
            Act::AccessIssued if self.registered(&p.allowed_disk_export_callers, actor) => Some(NormalReason::Backup),
            Act::RoleGranted if self.registered(&p.allowed_rbac_callers, actor) => Some(NormalReason::User),
            _ => None,
        }
    }

    fn suspicion(&self, actor: &Actor, at_ms: i64) -> Option<&Suspicion> {
        self.suspects.get(&actor.id).filter(|s| at_ms >= s.since_ms - SUSPICION_LEAD_MS)
    }

    fn suspect(&mut self, id: &str, s: Suspicion) -> bool {
        if id.trim().is_empty() || id.contains("[redacted") {
            return false;
        }
        match self.suspects.get_mut(id) {
            Some(old) if old.proven || !s.proven => {
                // The earliest sign counts, but a proof is not weakened by an older suspicion.
                if s.since_ms < old.since_ms && s.proven == old.proven {
                    *old = s;
                    return true;
                }
                false
            }
            Some(old) => {
                *old = s;
                true
            }
            None => {
                self.suspects.insert(id.to_string(), s);
                true
            }
        }
    }

    fn find_suspects(&mut self) {
        for (act, proven, code) in [(Act::IdentityCompromised, true, "identity_compromised"), (Act::IdentitySuspected, false, "identity_suspected")] {
            for f in &self.of(act).to_vec() {
                let mut reason = Reason::new(code, if proven { Certainty::Fact } else { Certainty::Estimate }).at(f.first_ms).shown_by(&[*f]);
                reason.values.extend(f.values.clone());
                let id = self.store.identity(&f.actor.id);
                self.suspect(&id, Suspicion { since_ms: f.first_ms, proven, reason });
            }
        }
        for (actor, reads) in self.bulk_reads() {
            if let Some(grant) = self.fresh_grant(&actor.id, reads.first_ms) {
                let reason = Reason::new("many_secrets_after_new_right", Certainty::Estimate)
                    .at(reads.first_ms)
                    .with("resources", reads.resources)
                    .with("granted_by", &grant.actor.id)
                    .shown_by(&[grant]);
                self.suspect(&actor.id, Suspicion { since_ms: grant.first_ms, proven: false, reason });
            }
        }
        // What a suspect gave to others, and who else works from its address. Twice, because one hop
        // can lead to another; further links would soon reach everybody.
        for _ in 0..2 {
            let mut found: Vec<(String, Suspicion)> = Vec::new();
            for f in self.of(Act::RoleGranted).iter().chain(self.of(Act::CredentialAdded)) {
                if !f.outcome.took_effect() || self.suspicion(&f.actor, f.first_ms).is_none() {
                    continue;
                }
                let target = self.store.identity(f.value("principal"));
                if target != f.actor.id {
                    let reason = Reason::new("prepared_by_suspect", Certainty::Estimate).at(f.first_ms).with("suspect", &f.actor.id).shown_by(&[*f]);
                    found.push((target, Suspicion { since_ms: f.first_ms, proven: false, reason }));
                }
            }
            for (ip, since_ms, suspect) in self.attacker_addresses() {
                for f in self.by_ip.get(ip.as_str()).into_iter().flatten().filter(|f| f.first_ms >= since_ms && f.actor.is_known() && f.actor.id != suspect) {
                    if self.is_usual(&f.actor, &ip, f.first_ms) || self.registered_for(f.act, &f.actor).is_some() {
                        continue;
                    }
                    let reason = Reason::new("same_address_as_suspect", Certainty::Estimate).at(f.first_ms).with("suspect", &suspect).shown_by(&[*f]);
                    found.push((f.actor.id.clone(), Suspicion { since_ms: f.first_ms, proven: false, reason }));
                }
            }
            let mut grew = false;
            for (id, s) in found {
                grew |= self.suspect(&id, s);
            }
            if !grew {
                break;
            }
        }
    }

    /// Addresses that suspects used and that are neither the company's nor shared by many.
    fn attacker_addresses(&self) -> Vec<(String, i64, String)> {
        let mut users: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for f in self.facts.iter().filter(|f| !f.ip.is_empty() && f.actor.is_known()) {
            users.entry(&f.ip).or_default().insert(&f.actor.id);
        }
        let mut out: BTreeMap<String, (i64, String)> = BTreeMap::new();
        for f in &self.facts {
            // The cheap question first: few records belong to a suspect.
            if self.suspicion(&f.actor, f.first_ms).is_none() || f.ip.is_empty() || self.is_office(&f.ip) || self.network_users.is_shared(&f.ip, f.first_ms) || users.get(f.ip.as_str()).is_some_and(|u| u.len() > SHARED_ADDRESS) {
                continue;
            }
            // An address that a suspect used all along says nothing about others who use it.
            if self.is_usual(&f.actor, &f.ip, f.first_ms) {
                continue;
            }
            let entry = out.entry(f.ip.clone()).or_insert_with(|| (f.first_ms, f.actor.id.clone()));
            if f.first_ms < entry.0 {
                *entry = (f.first_ms, f.actor.id.clone());
            }
        }
        out.into_iter().map(|(ip, (since, who))| (ip, since, who)).collect()
    }

    fn fresh_grant(&self, identity: &str, before_ms: i64) -> Option<&'a Fact> {
        self.of(Act::RoleGranted).iter().rev().copied().find(|g| {
            g.outcome.took_effect()
                && self.store.identity(g.value("principal")) == identity
                // A day of facts starts with its first act, so the grant may be a little later than it.
                && (before_ms - FRESH_GRANT_MS..=before_ms + HOUR_MS).contains(&g.first_ms)
                && !self.registered(&self.ctx.policy.cicd_principals, &g.actor)
        })
    }

    /// Identities that got the secrets of many resources within a day, without being known for it.
    fn bulk_reads(&self) -> Vec<(Actor, BulkRead<'a>)> {
        let threshold = DEFAULT_BULK_READS;
        let mut per_day: BTreeMap<(&str, i64), Vec<&'a Fact>> = BTreeMap::new();
        for f in self.of(Act::SecretRead) {
            if f.outcome.took_effect() && f.actor.is_known() && f.actor.kind != ActorKind::AzureService && self.registered_for(f.act, &f.actor).is_none() {
                per_day.entry((&f.actor.id, f.first_ms.div_euclid(DAY_MS))).or_default().push(f);
            }
        }
        let count = |facts: &[&Fact]| facts.iter().map(|f| f.resource.as_str()).collect::<BTreeSet<_>>().len();
        let busy: BTreeSet<(&str, i64)> = per_day
            .iter()
            .filter(|((who, day), facts)| {
                // A night's work spans two calendar days.
                let next = per_day.get(&(*who, day + 1)).map_or(&[][..], Vec::as_slice);
                let both: Vec<&Fact> = facts.iter().chain(next).copied().collect();
                count(&both) >= threshold
            })
            .map(|(key, _)| *key)
            .collect();
        let mut out: BTreeMap<&str, (Actor, BulkRead<'a>)> = BTreeMap::new();
        for (who, day) in &busy {
            if busy.iter().filter(|(w, d)| w == who && d < day).count() >= 3 {
                continue;
            }
            let mut facts = per_day[&(*who, *day)].clone();
            facts.extend(per_day.get(&(*who, day + 1)).into_iter().flatten());
            let Some(first) = facts.iter().min_by_key(|f| f.first_ms).copied() else { continue };
            out.entry(who).or_insert_with(|| {
                let resources = count(&facts);
                (first.actor.clone(), BulkRead { first_ms: first.first_ms, resources, facts })
            });
        }
        out.into_values().collect()
    }

    /// Judges a group of acts of one identity, the same for every topic.
    fn assess(&self, actor: &Actor, group: &[&'a Fact]) -> Assessment {
        let mut a = Assessment { verdict: Verdict::NeedsReview, certainty: Certainty::Estimate, normal: None, reasons: Vec::new(), unknowns: BTreeSet::new() };
        let good: Vec<&Fact> = group.iter().copied().filter(|f| f.outcome.took_effect()).collect();
        let act = group.first().map_or(Act::SecretRead, |f| f.act);
        if !actor.is_known() {
            a.unknowns.insert(String::from("caller_not_recorded"));
        }
        if good.iter().any(|f| f.outcome == Outcome::Unconfirmed) {
            a.unknowns.insert(String::from("end_not_recorded"));
        }
        let refused: Vec<&&Fact> = group.iter().filter(|f| f.outcome == Outcome::Refused).collect();
        if good.is_empty() {
            a.certainty = Certainty::Fact;
            a.verdict = Verdict::Attempt;
            let code = if refused.is_empty() { "ended_with_error" } else { "azure_refused" };
            a.reasons.push(Reason::new(code, Certainty::Fact).with("count", group.iter().map(|f| f.count).sum::<u32>()));
            if let Some(s) = group.iter().find_map(|f| self.suspicion(actor, f.last_ms)) {
                a.reasons.push(s.reason.clone());
            } else if let Some(normal) = self.registered_for(act, actor) {
                a.verdict = Verdict::PresumedNormal;
                a.certainty = Certainty::Estimate;
                a.normal = Some(normal);
                a.reasons.push(Reason::new("registered_work", Certainty::Fact));
            }
            return a;
        }
        if let (Some(no), Some(yes)) = (refused.iter().map(|f| f.first_ms).min(), good.iter().map(|f| f.last_ms).max()) {
            if no < yes {
                a.reasons.push(Reason::new("succeeded_after_refusal", Certainty::Fact).at(no).shown_by(group));
            }
        }
        // The gravest finding about any of the acts decides.
        if let Some(s) = good.iter().filter_map(|f| self.suspicion(actor, f.last_ms)).max_by_key(|s| s.proven) {
            a.reasons.push(s.reason.clone());
            a.verdict = if s.proven { Verdict::ConfirmedBreach } else { Verdict::Suspected };
            a.certainty = if s.proven { Certainty::Fact } else { Certainty::Estimate };
            return a;
        }
        let access = good.iter().filter_map(|f| f.access.as_ref()).max_by_key(|x| x.checked_at_ms);
        let mut odd_right = false;
        if let Some(x) = access.filter(|x| x.state == AccessState::Explained) {
            if x.ways.iter().all(|w| promises_only_reading(&w.role)) && matches!(act, Act::SecretRead | Act::AccessIssued | Act::RemoteCommand) {
                odd_right = true;
                a.reasons.push(Reason::new("role_named_for_reading_allows_it", Certainty::Fact).with("role", &x.ways[0].role));
            }
            let since = good.iter().map(|f| f.first_ms).min().unwrap_or(0);
            if let Some(change) = self.role_change_before(&x.ways, since) {
                odd_right = true;
                a.reasons.push(Reason::new("role_changed_before_use", Certainty::Fact).at(change.last_ms).with("by", &change.actor.id).shown_by(&[change]));
            }
        }
        if let Some(normal) = self.registered_for(act, actor) {
            a.verdict = Verdict::PresumedNormal;
            a.normal = Some(normal);
            a.reasons.push(Reason::new("registered_work", Certainty::Fact));
            return a;
        }
        if actor.kind == ActorKind::AzureService {
            a.verdict = Verdict::PresumedNormal;
            a.normal = Some(NormalReason::Service);
            a.reasons.push(Reason::new("azure_service_acts", Certainty::Fact));
            return a;
        }
        let without_ip = good.iter().any(|f| f.ip.is_empty());
        if without_ip {
            a.unknowns.insert(String::from("address_not_recorded"));
        }
        if odd_right {
            return a;
        }
        let last_day = good.iter().map(|f| f.last_ms.div_euclid(DAY_MS)).max().unwrap_or(0);
        if actor.kind != ActorKind::User && actor.is_known() {
            // The same act on the same resource, day after day.
            let days = good.iter().map(|f| f.first_ms.div_euclid(DAY_MS)).filter(|d| *d < last_day).collect::<BTreeSet<_>>().len();
            if days >= 3 {
                a.verdict = Verdict::PresumedNormal;
                a.normal = Some(NormalReason::Automation);
                a.reasons.push(Reason::new("same_act_on_earlier_days", Certainty::Fact).with("days", days));
                return a;
            }
        }
        let strange: BTreeSet<&str> = good
            .iter()
            .filter(|f| !f.ip.is_empty() && !self.is_office(&f.ip) && !self.network_users.is_shared(&f.ip, f.first_ms) && !self.is_usual(actor, &f.ip, f.first_ms))
            .map(|f| f.ip.as_str())
            .collect();
        if strange.is_empty() && !without_ip {
            a.verdict = Verdict::PresumedNormal;
            a.normal = Some(if actor.kind == ActorKind::User { NormalReason::User } else { NormalReason::Automation });
            a.reasons.push(Reason::new("usual_address", Certainty::Fact));
        } else if let Some(ip) = strange.first() {
            a.reasons.push(Reason::new("address_not_usual", Certainty::Estimate).with("address", ip));
        }
        a
    }

    fn role_change_before(&self, ways: &[super::AccessWay], at_ms: i64) -> Option<&'a Fact> {
        let roles: Vec<String> = ways.iter().map(|w| w.role.to_ascii_lowercase()).collect();
        self.of(Act::RoleDefinitionChanged).iter().rev().copied().find(|c| {
            c.outcome.took_effect()
                && (at_ms - ROLE_CHANGE_MS..=at_ms + HOUR_MS).contains(&c.last_ms)
                && !self.registered(&self.ctx.policy.cicd_principals, &c.actor)
                && (roles.iter().any(|r| c.resource.ends_with(r.as_str())) || ways.iter().any(|w| w.role_changed_at_ms == Some(c.last_ms)))
        })
    }

    fn case(&self, topic: Topic, actor: &Actor, resource: &str, group: &[&'a Fact], mut a: Assessment, steps: Vec<RemediationStep>) -> Case {
        let sum = |wanted: &dyn Fn(Outcome) -> bool| group.iter().filter(|f| wanted(f.outcome)).map(|f| f.count).sum();
        let mut why = group.iter().filter(|f| f.outcome.took_effect()).filter_map(|f| f.access.as_ref()).max_by_key(|x| x.checked_at_ms).cloned();
        if let Some(why) = why.as_mut() {
            self.complete(why);
        }
        let mut ips: Vec<String> = group.iter().map(|f| f.ip.clone()).filter(|ip| !ip.is_empty()).collect::<BTreeSet<_>>().into_iter().collect();
        ips.truncate(MAX_IPS);
        let needs_work = matches!(a.verdict, Verdict::ConfirmedBreach | Verdict::Suspected | Verdict::NeedsReview);
        let mut remediation = sum_up(if needs_work { steps } else { Vec::new() });
        if needs_work {
            if let Some(block) = self.block_of(&ips, group) {
                // Good to know, but a blocked address does not make a stolen key harmless.
                remediation.steps.push(done("address_blocked", block));
            }
        }
        let evidence = self.evidence_of(group, &mut a, &remediation.steps);
        Case {
            id: case_id(topic, &actor.id, resource),
            topic,
            verdict: a.verdict,
            certainty: a.certainty,
            normal_reason: a.normal,
            subscription_id: group.iter().map(|f| f.subscription.clone()).find(|s| !s.is_empty()).unwrap_or_default(),
            resource_id: resource.to_string(),
            actor: actor.clone(),
            source_ips: ips,
            first_ms: group.iter().map(|f| f.first_ms).min().unwrap_or(0),
            last_ms: group.iter().map(|f| f.last_ms).max().unwrap_or(0),
            succeeded: sum(&Outcome::took_effect),
            refused: sum(&|o| o == Outcome::Refused),
            reasons: a.reasons,
            why_allowed: why,
            remediation,
            unknowns: a.unknowns.into_iter().collect(),
            evidence,
            history: Vec::new(),
            priority: Priority::default(),
            priority_because: Vec::new(),
            incident_id: String::new(),
            title: None,
            summary: None,
            last_report: None,
        }
    }

    /// Pointers to the records of the case itself, and to every other one that a reason or a step
    /// rests on. A reason that names no record of its own is about the acts of the case.
    fn evidence_of(&self, group: &[&'a Fact], a: &mut Assessment, steps: &[RemediationStep]) -> Vec<EvidencePointer> {
        let mut found: BTreeMap<String, EvidencePointer> = BTreeMap::new();
        for f in group {
            point_at(&mut found, f);
        }
        let own = |wanted: &dyn Fn(Outcome) -> bool| -> Vec<String> { found.values().filter(|e| wanted(e.outcome)).map(|e| e.id.clone()).collect() };
        let good = own(&Outcome::took_effect);
        let about = if good.is_empty() { own(&|_| true) } else { good };
        for r in a.reasons.iter_mut().filter(|r| r.evidence.is_empty() && r.code != "registered_work") {
            r.evidence.clone_from(&about);
        }
        let named: BTreeSet<&String> = a.reasons.iter().flat_map(|r| &r.evidence).chain(steps.iter().flat_map(|s| &s.evidence)).collect();
        for id in named {
            if !found.contains_key(id) {
                for f in self.by_evidence.get(id).into_iter().flatten() {
                    point_at(&mut found, f);
                }
            }
        }
        let mut all: Vec<EvidencePointer> = found.into_values().collect();
        all.sort_by(|x, y| y.last_ms.cmp(&x.last_ms).then_with(|| x.id.cmp(&y.id)));
        if all.len() > MAX_EVIDENCE {
            all.truncate(MAX_EVIDENCE);
            a.unknowns.insert(String::from("evidence_list_shortened"));
            let kept: BTreeSet<&str> = all.iter().map(|e| e.id.as_str()).collect();
            for r in &mut a.reasons {
                r.evidence.retain(|id| kept.contains(id.as_str()));
            }
        }
        all
    }

    /// Adds when a role was given, and whether it was switched on for a limited time.
    fn complete(&self, why: &mut super::AccessExplanation) {
        for way in &mut why.ways {
            let grant = self.of(Act::RoleGranted).iter().rev().find(|g| g.outcome.took_effect() && way.assignment_id.eq_ignore_ascii_case(&g.resource));
            if let Some(g) = grant {
                way.granted_at_ms = Some(g.first_ms);
                way.activated = Some(is_privileged_identity_management(&g.actor));
            }
        }
        if why.state == AccessState::Explained && why.ways.iter().all(|w| w.activated.is_none()) {
            why.notes.push(String::from("activation_not_known"));
        }
    }

    fn block_of(&self, ips: &[String], group: &[&Fact]) -> Option<&'a Fact> {
        let since = group.iter().map(|f| f.first_ms).min().unwrap_or(0);
        self.of(Act::AddressBlocked).iter().copied().find(|b| {
            b.outcome.took_effect() && b.last_ms >= since && !ips.is_empty() && b.value("addresses").split(',').any(|r| ips.iter().any(|ip| in_range(ip, r)))
        })
    }

    fn deleted_after(&self, resource: &str, at_ms: i64) -> Option<&'a Fact> {
        self.of(Act::ResourceDeleted).iter().rev().copied().find(|d| {
            d.outcome == Outcome::Succeeded && d.last_ms >= at_ms && !d.resource.is_empty()
                && (resource == d.resource || resource.strip_prefix(d.resource.as_str()).is_some_and(|rest| rest.starts_with('/')))
        })
    }

    /// Whether something that a suspect left behind is still there: a deletion on record, or a later
    /// look at the resource itself.
    fn removal_step(&self, code: &str, resource: &str, since_ms: i64, removal: Act) -> RemediationStep {
        let removed = self.of(removal).iter().rev().copied().find(|d| d.outcome.took_effect() && d.last_ms >= since_ms && d.resource == resource);
        if let Some(by) = removed.or_else(|| self.deleted_after(resource, since_ms)) {
            return done(code, by);
        }
        match self.ctx.exists.get(resource).filter(|(_, read_ms)| *read_ms >= since_ms) {
            Some((false, read_ms)) => RemediationStep { done_at_ms: Some(*read_ms), ..step(code, RemediationState::Done, "resource_read") },
            Some((true, _)) => step(code, RemediationState::Open, "resource_read"),
            None => step(code, RemediationState::Open, "no_removal_record"),
        }
    }

    fn groups(&self, act: Act) -> BTreeMap<(String, String), Vec<&'a Fact>> {
        let mut out: BTreeMap<(String, String), Vec<&'a Fact>> = BTreeMap::new();
        for f in self.of(act) {
            out.entry((f.actor.id.clone(), f.resource.clone())).or_default().push(f);
        }
        out
    }

    fn secret_steps(&self, resource: &str, group: &[&'a Fact]) -> Vec<RemediationStep> {
        let last_read = group.iter().filter(|f| f.outcome.took_effect()).map(|f| f.last_ms).max().unwrap_or(0);
        if let Some(gone) = self.deleted_after(resource, last_read) {
            return vec![done("secret_replaced", gone)];
        }
        let later: Vec<&'a Fact> = self.of(Act::SecretReplaced).iter().copied()
            .filter(|r| r.resource == resource && r.outcome.took_effect() && r.last_ms >= last_read).collect();
        let (by_suspect, valid): (Vec<&Fact>, Vec<&Fact>) = later.iter().copied().partition(|r| self.suspicion(&r.actor, r.last_ms).is_some());
        if let Some(off) = valid.iter().copied().find(|r| r.value("slot") == "off") {
            return vec![done("secret_replaced", off)];
        }
        let missing = |code: &str| {
            step(code, RemediationState::Open, if by_suspect.is_empty() { "no_replacement_record" } else { "replaced_by_suspect" })
        };
        let kind = group.iter().map(|f| replacement_of(&f.operation)).find(|k| *k != Replacement::NotRecorded).unwrap_or(Replacement::NotRecorded);
        match kind {
            Replacement::NotRecorded => vec![step("secret_replaced", RemediationState::Unknown, "replacement_not_recorded")],
            Replacement::One => vec![valid.last().map_or_else(|| missing("secret_replaced"), |r| done("secret_replaced", r))],
            Replacement::TwoKeys => {
                let unnamed = valid.iter().any(|r| r.value("slot").is_empty() && r.value("named").is_empty());
                [("first_key_replaced", "1"), ("second_key_replaced", "2")]
                    .into_iter()
                    .map(|(code, slot)| match valid.iter().rev().find(|r| r.value("slot") == slot) {
                        Some(r) => done(code, r),
                        // A key was replaced, but the record does not say which one.
                        None if unnamed => step(code, RemediationState::Unknown, "key_name_not_recorded"),
                        None => missing(code),
                    })
                    .collect()
            }
        }
    }

    fn secret_cases(&self, out: &mut Vec<Case>) {
        for ((_, resource), group) in self.groups(Act::SecretRead) {
            let actor = group[0].actor.clone();
            let mut a = self.assess(&actor, &group);
            let reads: Vec<&Fact> = group.iter().copied().filter(|f| f.outcome.took_effect()).collect();
            if !reads.is_empty() {
                self.judge_use(&actor, &resource, &reads, &mut a);
            }
            if a.verdict != Verdict::PresumedNormal && group.iter().any(|f| f.source == SOURCE_KEY_VAULT) {
                a.unknowns.insert(String::from("vault_rights_not_checked"));
            }
            let steps = self.secret_steps(&resource, &group);
            out.push(self.case(Topic::SecretExposure, &actor, &resource, &group, a, steps));
        }
    }

    /// Who used the key after it was read, and whether that goes on.
    fn judge_use(&self, reader: &Actor, resource: &str, reads: &[&Fact], a: &mut Assessment) {
        if !self.ctx.request_logs.contains(resource) {
            if a.verdict != Verdict::PresumedNormal {
                a.unknowns.insert(String::from("use_of_the_key_not_visible"));
            }
            return;
        }
        let read_ms = reads.iter().map(|f| f.first_ms).min().unwrap_or(0);
        let uses: Vec<&'a Fact> = self.of(Act::KeyUsed).iter().copied().filter(|u| u.resource == resource && u.outcome.took_effect() && u.operation != OPERATION_REQUEST_WITH_IDENTITY).collect();
        let networks_before: BTreeSet<Option<String>> = uses.iter().filter(|u| u.first_ms < read_ms).map(|u| network_of(&u.ip)).collect();
        let used_before = |ip: &str| networks_before.contains(&network_of(ip));
        let stranger: Vec<&&Fact> = uses
            .iter()
            .filter(|u| u.last_ms >= read_ms && !u.ip.is_empty() && !self.is_office(&u.ip) && !self.network_users.is_shared(&u.ip, u.first_ms) && !used_before(&u.ip))
            // The reader who tries the key at the usual desk is no stranger.
            .filter(|u| !self.is_usual(reader, &u.ip, u.first_ms))
            .collect();
        let Some(first) = stranger.iter().find(|u| u.first_ms.max(read_ms) - read_ms <= FIRST_USE_MS) else { return };
        a.reasons.push(
            Reason::new("first_use_after_read", Certainty::Estimate)
                .at(first.first_ms.max(read_ms))
                .with("address", &first.ip)
                .shown_by(&[**first])
                .with("same_address_as_reader", reads.iter().any(|r| r.ip == first.ip || (is_masked(&first.ip) && network_of(&r.ip) == network_of(&first.ip)))),
        );
        // Without earlier uses on record, "new" may only mean that nobody looked before.
        if !uses.iter().any(|u| u.first_ms < read_ms - DAY_MS) {
            a.unknowns.insert(String::from("use_before_the_read_not_known"));
        }
        if let Some(last) = stranger.iter().filter(|u| network_of(&u.ip) == network_of(&first.ip)).max_by_key(|u| u.last_ms) {
            if self.ctx.now_ms - last.last_ms <= DAY_MS && last.last_ms > first.first_ms {
                a.reasons.push(Reason::new("calls_go_on", Certainty::Fact).at(last.last_ms).with("count", last.count).shown_by(&[**last]));
            }
        }
        match a.verdict {
            Verdict::NeedsReview => a.verdict = Verdict::Suspected,
            // Reading a key for a new application looks the same.
            Verdict::PresumedNormal if a.normal == Some(NormalReason::User) => {
                a.verdict = Verdict::NeedsReview;
                a.normal = None;
            }
            _ => {}
        }
    }

    fn temporary_access_cases(&self, out: &mut Vec<Case>) {
        let ends = self.of(Act::AccessEnded);
        let ended = |f: &Fact| ends.iter().copied().find(|e| e.resource == f.resource && e.outcome.took_effect() && e.last_ms >= f.last_ms);
        for ((_, resource), group) in self.groups(Act::AccessIssued) {
            let actor = group[0].actor.clone();
            let mut a = self.assess(&actor, &group);
            let issued: Vec<&Fact> = group.iter().copied().filter(|f| f.outcome.took_effect()).collect();
            let mut steps = Vec::new();
            if let Some(last) = issued.iter().max_by_key(|f| f.last_ms) {
                let expires = issued.iter().filter_map(|f| Some(f.last_ms + f.value("seconds").parse::<i64>().ok()?.saturating_mul(1_000))).max();
                let all_timed = issued.iter().all(|f| f.value("seconds").parse::<i64>().is_ok());
                steps.push(if let Some(by) = ended(last).or_else(|| self.deleted_after(&resource, last.last_ms)) {
                    done("access_revoked", by)
                } else if let Some(at) = expires.filter(|at| all_timed && *at <= self.ctx.now_ms) {
                    RemediationStep { done_at_ms: Some(at), ..step("access_revoked", RemediationState::Done, "expired") }
                } else {
                    a.reasons.push(Reason::new("no_revoke_record", Certainty::Fact).at(last.last_ms));
                    if !all_timed {
                        a.unknowns.insert(String::from("duration_not_recorded"));
                    }
                    step("access_revoked", RemediationState::Open, "no_end_record")
                });
                // Backup takes every link back that it issues, and does so for more than one disk.
                let all_ended = issued.iter().all(|f| ended(f).is_some_and(|e| e.actor.id == actor.id));
                if a.verdict == Verdict::NeedsReview && actor.kind != ActorKind::User && actor.is_known() && all_ended {
                    let pairs = self.of(Act::AccessIssued).iter().copied()
                        .filter(|f| f.actor.id == actor.id && f.outcome.took_effect() && ended(f).is_some())
                        .map(|f| (f.resource.as_str(), f.first_ms.div_euclid(DAY_MS))).collect::<BTreeSet<_>>().len();
                    if pairs >= 2 && !a.reasons.iter().any(|r| r.code.starts_with("role_")) {
                        a.verdict = Verdict::PresumedNormal;
                        a.normal = Some(NormalReason::Backup);
                        a.reasons.push(Reason::new("issued_and_revoked_in_pairs", Certainty::Fact).with("pairs", pairs));
                    }
                }
                if a.verdict != Verdict::PresumedNormal {
                    a.unknowns.insert(String::from("download_not_visible"));
                }
            }
            out.push(self.case(Topic::TemporaryAccess, &actor, &resource, &group, a, steps));
        }
    }

    /// Roles that a suspect gave away. Ordinary role assignments are judged by their own control.
    fn role_cases(&self, out: &mut Vec<Case>) {
        for ((_, resource), group) in self.groups(Act::RoleGranted) {
            let suspicious = group.iter().any(|f| f.outcome.took_effect() && self.suspicion(&f.actor, f.first_ms).is_some());
            if !suspicious {
                continue;
            }
            let actor = group[0].actor.clone();
            let mut a = self.assess(&actor, &group);
            a.reasons.push(Reason::new("role_given", Certainty::Fact).at(group[0].first_ms).with("role", group[0].value("role")).with("principal", group[0].value("principal")));
            let since = group.iter().map(|f| f.first_ms).max().unwrap_or(0);
            let steps = vec![self.removal_step("role_removed", &resource, since, Act::RoleRemoved)];
            out.push(self.case(Topic::RoleAssignment, &actor, &resource, &group, a, steps));
        }
    }

    fn ai_account_cases(&self, out: &mut Vec<Case>) {
        for ((_, resource), group) in self.groups(Act::AiAccountCreated) {
            if !group.iter().any(|f| f.outcome.took_effect() && self.suspicion(&f.actor, f.first_ms).is_some()) {
                continue;
            }
            let actor = group[0].actor.clone();
            let mut a = self.assess(&actor, &group);
            let since = group.iter().map(|f| f.first_ms).max().unwrap_or(0);
            if self.ctx.request_logs.contains(&resource) {
                let mut uses: Vec<&Fact> = self.of(Act::KeyUsed).iter().copied().filter(|u| u.resource == resource && u.outcome.took_effect()).collect();
                uses.sort_by_key(|u| core::cmp::Reverse(u.last_ms));
                if let Some(last) = uses.first() {
                    let count: u32 = uses.iter().map(|u| u.count).sum();
                    a.reasons.push(Reason::new("requests_to_account", Certainty::Fact).at(last.last_ms).with("count", count).shown_by(&uses[..uses.len().min(MAX_IPS)]));
                }
            } else {
                a.unknowns.insert(String::from("use_of_the_key_not_visible"));
            }
            let steps = vec![self.removal_step("account_removed", &resource, since, Act::ResourceDeleted)];
            out.push(self.case(Topic::AiAccount, &actor, &resource, &group, a, steps));
        }
    }

    fn plain_cases(&self, out: &mut Vec<Case>) {
        let topics = [
            (Act::RemoteCommand, Topic::RemoteCommand, "machine_checked"),
            (Act::SubscriptionCanceled, Topic::ControlChange, "change_reverted"),
            (Act::AccessElevated, Topic::ControlChange, "change_reverted"),
            (Act::PolicyWeakened, Topic::ControlChange, "change_reverted"),
            (Act::QuotaChanged, Topic::ControlChange, "change_reverted"),
            (Act::ModelDeployed, Topic::ControlChange, "change_reverted"),
            (Act::PublishingAccess, Topic::ControlChange, "change_reverted"),
        ];
        for (act, topic, code) in topics {
            for ((_, resource), group) in self.groups(act) {
                let actor = group[0].actor.clone();
                let mut a = self.assess(&actor, &group);
                // Refused changes of settings are everyday noise.
                if a.verdict == Verdict::Attempt && topic == Topic::ControlChange && !matches!(act, Act::SubscriptionCanceled | Act::AccessElevated) {
                    continue;
                }
                // These are rare and wide. A usual address does not make them ordinary.
                if a.verdict == Verdict::PresumedNormal && a.normal == Some(NormalReason::User) && matches!(act, Act::SubscriptionCanceled | Act::AccessElevated) {
                    a.verdict = Verdict::NeedsReview;
                    a.normal = None;
                }
                let mut change = Reason::new(change_code(act), Certainty::Fact).at(group[0].first_ms);
                change.values.extend(group[0].values.clone());
                a.reasons.push(change);
                if act == Act::RemoteCommand && a.verdict != Verdict::PresumedNormal {
                    a.unknowns.insert(String::from("command_text_not_visible"));
                }
                let deleted = self.deleted_after(&resource, group.iter().map(|f| f.last_ms).max().unwrap_or(0));
                let steps = vec![deleted.map_or_else(|| step(code, RemediationState::Unknown, "needs_a_person"), |d| done(code, d))];
                // Several kinds of change can meet on one subscription.
                let mut case = self.case(topic, &actor, &resource, &group, a, steps);
                case.id = case_id(topic, &format!("{act:?}|{}", actor.id), &resource);
                out.push(case);
            }
        }
        for f in self.of(Act::UnfamiliarSignIn) {
            let mut a = Assessment { verdict: Verdict::NeedsReview, certainty: Certainty::Estimate, normal: None, reasons: Vec::new(), unknowns: BTreeSet::new() };
            let mut why = Reason::new("little_history_and_new_network", Certainty::Estimate).at(f.first_ms);
            why.values.extend(f.values.clone());
            a.reasons.push(why);
            if f.value("carrier").is_empty() {
                a.unknowns.insert(String::from("carrier_not_recorded"));
            }
            if let Some(s) = self.suspicion(&f.actor, f.last_ms) {
                a.verdict = if s.proven { Verdict::ConfirmedBreach } else { Verdict::Suspected };
                a.reasons.push(s.reason.clone());
            } else if self.store.network_became_usual(&f.actor.id, &f.ip, f.first_ms) {
                a.verdict = Verdict::PresumedNormal;
                a.normal = Some(NormalReason::User);
                a.reasons.push(Reason::new("network_became_usual", Certainty::Fact));
            }
            let network = network_of(&f.ip).unwrap_or_default();
            let steps = vec![step("user_asked", RemediationState::Unknown, "needs_a_person")];
            out.push(self.case(Topic::UnfamiliarSignIn, &f.actor, &network, &[*f], a, steps));
        }
    }

    fn credential_cases(&self, out: &mut Vec<Case>) {
        for ((_, resource), group) in self.groups(Act::CredentialAdded) {
            let actor = group[0].actor.clone();
            let mut a = self.assess(&actor, &group);
            let target = self.store.identity(group[0].value("principal"));
            if a.verdict == Verdict::NeedsReview || a.verdict == Verdict::PresumedNormal {
                if let Some(s) = self.suspects.get(&target).filter(|s| s.reason.code != "prepared_by_suspect") {
                    a.reasons.push(Reason::new("target_is_suspect", s.reason.certainty).with("suspect", &target));
                    a.verdict = Verdict::Suspected;
                    a.normal = None;
                }
            }
            let since = group.iter().map(|f| f.last_ms).max().unwrap_or(0);
            let steps = vec![self.removal_step("credential_removed", &resource, since, Act::CredentialRemoved)];
            out.push(self.case(Topic::IdentityCredential, &actor, &resource, &group, a, steps));
        }
        // An application that was taken over keeps working for the attacker until its secrets are new.
        for (id, s) in &self.suspects {
            let Some(first) = self.facts.iter().filter(|f| f.actor.id == *id && f.outcome.took_effect()).min_by_key(|f| f.first_ms) else { continue };
            if first.actor.kind != ActorKind::Application || s.reason.code == "same_address_as_suspect" {
                continue;
            }
            let after = |act: Act| {
                self.of(act).iter().rev().copied().find(|f| {
                    f.last_ms >= s.since_ms && f.outcome.took_effect() && self.store.identity(f.value("principal")) == *id && self.suspicion(&f.actor, f.last_ms).is_none()
                })
            };
            let steps = vec![match after(Act::CredentialRemoved) {
                Some(by) => done("app_secrets_replaced", by),
                None if self.ctx.sees_entra_changes => step("app_secrets_replaced", RemediationState::Open, "no_replacement_record"),
                None => step("app_secrets_replaced", RemediationState::Unknown, "entra_changes_not_connected"),
            }];
            let a = Assessment {
                verdict: if s.proven { Verdict::ConfirmedBreach } else { Verdict::Suspected },
                certainty: if s.proven { Certainty::Fact } else { Certainty::Estimate },
                normal: None,
                reasons: vec![s.reason.clone()],
                unknowns: BTreeSet::from([String::from("kind_of_app_not_known")]),
            };
            out.push(self.case(Topic::IdentityCredential, &first.actor, id, &[*first], a, steps));
        }
    }

    fn bulk_cases(&self, out: &mut Vec<Case>) {
        for (actor, bulk) in self.bulk_reads() {
            let mut a = self.assess(&actor, &bulk.facts);
            if a.verdict == Verdict::PresumedNormal {
                // The address is usual, the amount is not.
                a.verdict = Verdict::NeedsReview;
                a.normal = None;
            }
            a.reasons.push(Reason::new("many_secrets_in_a_day", Certainty::Fact).at(bulk.first_ms).with("resources", bulk.resources));
            // Each key is followed in the case of its resource; here they are summed up.
            let mut by_resource: BTreeMap<&str, Vec<&'a Fact>> = BTreeMap::new();
            for f in &bulk.facts {
                by_resource.entry(&f.resource).or_default().push(f);
            }
            let states: Vec<RemediationState> = by_resource.iter().map(|(r, group)| sum_up(self.secret_steps(r, group)).state).collect();
            let has = |s: RemediationState| states.contains(&s);
            let (state, basis) = if states.iter().all(|s| *s == RemediationState::Done) {
                (RemediationState::Done, "see_each_resource")
            } else if has(RemediationState::Open) || has(RemediationState::Partial) {
                (RemediationState::Open, "see_each_resource")
            } else {
                (RemediationState::Unknown, "replacement_not_recorded")
            };
            out.push(self.case(Topic::BulkRead, &actor, "", &bulk.facts, a, vec![step("every_key_replaced", state, basis)]));
        }
    }

    /// Records of what people did about the cases found so far.
    fn countermeasure_cases(&self, out: &mut Vec<Case>) {
        let mut answers: BTreeMap<(Act, String), BTreeSet<String>> = BTreeMap::new();
        for case in out.iter().filter(|c| matches!(c.verdict, Verdict::ConfirmedBreach | Verdict::Suspected | Verdict::NeedsReview)) {
            for s in case.remediation.steps.iter().filter(|s| s.basis == "activity_record") {
                let acts: &[Act] = match s.code.as_str() {
                    "access_revoked" => &[Act::AccessEnded],
                    "role_removed" => &[Act::RoleRemoved],
                    "credential_removed" | "app_secrets_replaced" => &[Act::CredentialRemoved],
                    "address_blocked" => &[Act::AddressBlocked],
                    _ => &[Act::SecretReplaced],
                };
                for act in acts {
                    for f in self.of(*act).iter().filter(|f| Some(f.last_ms) == s.done_at_ms && f.actor.id == s.done_by && f.actor.id != case.actor.id) {
                        answers.entry((*act, format!("{}|{}", f.actor.id, f.resource))).or_default().insert(case.id.clone());
                    }
                }
            }
        }
        let mut found = Vec::new();
        for ((act, key), cases) in answers {
            let group: Vec<&'a Fact> = self.of(act).iter().copied().filter(|f| format!("{}|{}", f.actor.id, f.resource) == key && f.outcome.took_effect()).collect();
            let Some(first) = group.first() else { continue };
            let ids: Vec<&str> = cases.iter().map(String::as_str).take(10).collect();
            let reason = Reason::new("answers_a_case", Certainty::Fact).at(first.first_ms).with("cases", ids.join(","));
            let a = Assessment { verdict: Verdict::Response, certainty: Certainty::Fact, normal: None, reasons: vec![reason], unknowns: BTreeSet::new() };
            found.push(self.case(Topic::Countermeasure, &first.actor, &first.resource, &group, a, Vec::new()));
        }
        // An attacker who replaces a key locks the owner out and keeps the new key.
        for ((_, resource), group) in self.groups(Act::SecretReplaced) {
            if group.iter().any(|f| f.outcome.took_effect() && self.suspicion(&f.actor, f.last_ms).is_some()) {
                let actor = group[0].actor.clone();
                let mut a = self.assess(&actor, &group);
                a.reasons.push(Reason::new("replaced_by_suspect", Certainty::Fact));
                let steps = self.secret_steps(&resource, &group);
                let mut case = self.case(Topic::ControlChange, &actor, &resource, &group, a, steps);
                case.id = case_id(Topic::ControlChange, &format!("replaced|{}", actor.id), &resource);
                found.push(case);
            }
        }
        out.append(&mut found);
    }
}

/// Adds a fact to the pointer of its evidence.
fn point_at(found: &mut BTreeMap<String, EvidencePointer>, f: &Fact) {
    let id = f.evidence_id();
    let e = found.entry(id.clone()).or_insert_with(|| EvidencePointer {
        id, source: f.source.clone(), operation: f.operation.clone(), outcome: f.outcome, actor_id: f.actor.id.clone(), resource_id: f.resource.clone(),
        addresses: Vec::new(), first_ms: f.first_ms, last_ms: f.last_ms, count: 0,
    });
    e.count = e.count.saturating_add(f.count);
    e.first_ms = e.first_ms.min(f.first_ms);
    e.last_ms = e.last_ms.max(f.last_ms);
    if !f.ip.is_empty() && e.addresses.len() < MAX_IPS && !e.addresses.contains(&f.ip) {
        e.addresses.push(f.ip.clone());
    }
}

struct BulkRead<'a> {
    first_ms: i64,
    resources: usize,
    facts: Vec<&'a Fact>,
}

/// Azure itself writes the assignment when someone activates a role for a limited time.
fn is_privileged_identity_management(actor: &Actor) -> bool {
    let name = actor.name.to_ascii_lowercase();
    name == "ms-pim" || name == "01fc33a7-78ba-4d2f-a4b7-768e336e890e"
}

fn change_code(act: Act) -> &'static str {
    match act {
        Act::SubscriptionCanceled => "subscription_canceled",
        Act::AccessElevated => "access_elevated",
        Act::PolicyWeakened => "policy_changed",
        Act::QuotaChanged => "quota_changed",
        Act::ModelDeployed => "model_deployed",
        Act::PublishingAccess => "publishing_access_opened",
        _ => "remote_command",
    }
}

fn text_of<T: serde::Serialize>(value: T) -> String {
    serde_json::to_value(value).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

/// Sorts, limits, and compares with the earlier judgement.
fn finish(mut cases: Vec<Case>, now_ms: i64, previous: &[Case]) -> Judgement {
    cases.sort_by_key(|c| (c.verdict, core::cmp::Reverse(c.last_ms)));
    let total = cases.len();
    let mut normal = 0_usize;
    cases.retain(|c| {
        normal += usize::from(c.verdict == Verdict::PresumedNormal);
        c.verdict != Verdict::PresumedNormal || normal <= MAX_NORMAL_CASES
    });
    cases.truncate(MAX_CASES);
    let shortened = cases.len() < total;
    for c in &mut cases {
        let (priority, because) = priority_of(c);
        (c.priority, c.priority_because) = (priority, vec![String::from(because)]);
    }
    group_incidents(&mut cases, previous);
    let before: BTreeMap<&str, &Case> = previous.iter().map(|c| (c.id.as_str(), c)).collect();
    let mut follow_ups = Vec::new();
    for c in &mut cases {
        if let Some(old) = before.get(c.id.as_str()) {
            c.history.clone_from(&old.history);
            let old_codes: BTreeSet<&str> = old.reasons.iter().map(|r| r.code.as_str()).collect();
            let because: Vec<String> = c.reasons.iter().map(|r| r.code.clone()).filter(|r| !old_codes.contains(r.as_str())).collect();
            let same_acts = c.last_ms <= old.last_ms;
            if c.verdict != old.verdict {
                c.history.push(Correction {
                    at_ms: now_ms, field: String::from("verdict"), from: text_of(old.verdict), to: text_of(c.verdict),
                    // Nothing new was done, so the earlier verdict was wrong about the same acts.
                    was_wrong: same_acts, because,
                });
            }
            if c.remediation.state != old.remediation.state {
                let because = c.remediation.steps.iter().filter(|s| !old.remediation.steps.contains(s)).map(|s| s.basis.clone()).collect::<BTreeSet<_>>();
                c.history.push(Correction {
                    at_ms: now_ms, field: String::from("remediation"), from: text_of(old.remediation.state), to: text_of(c.remediation.state),
                    was_wrong: same_acts && old.remediation.state == RemediationState::Done, because: because.into_iter().collect(),
                });
            }
            let extra = c.history.len().saturating_sub(MAX_HISTORY);
            c.history.drain(..extra);
        }
        if !matches!(c.verdict, Verdict::ConfirmedBreach | Verdict::Suspected) {
            continue;
        }
        let mut tell = |code: &'static str, at_ms: i64| follow_ups.push(FollowUp { case_id: c.id.clone(), code, at_ms });
        for (reason, code) in [("first_use_after_read", "key_used_by_stranger"), ("many_secrets_after_new_right", "many_secrets_after_new_right")] {
            if let Some(r) = c.reasons.iter().find(|r| r.code == reason) {
                // Many secrets are one message, not one for every resource.
                if code == "key_used_by_stranger" || c.topic == Topic::BulkRead {
                    tell(code, r.at_ms.unwrap_or(c.last_ms));
                }
            }
        }
        let open = c.remediation.steps.iter().any(|s| s.state == RemediationState::Open);
        if open && now_ms - c.last_ms >= OVERDUE_MS && matches!(c.topic, Topic::SecretExposure | Topic::TemporaryAccess | Topic::RoleAssignment | Topic::AiAccount | Topic::IdentityCredential) {
            tell("still_open_after_a_day", c.last_ms + OVERDUE_MS);
        }
    }
    Judgement { cases, follow_ups, shortened }
}
