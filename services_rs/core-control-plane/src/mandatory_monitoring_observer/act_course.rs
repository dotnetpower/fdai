// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! How an act that goes on is told: once at its start, and again only when it became something else.
//!
//! Rules that count within ten minutes find a long act again in every window. One person who deletes
//! four resource groups in a row is one act, and so is a script that asks for the same key all day. The
//! first finding is sent at once. Later ones add their numbers and places to the same alert. It is sent
//! again when the act reaches a production resource group for the first time or grows to four times what
//! was told. Another account, another known address, another subscription, and an act after a pause are
//! acts of their own.

use std::collections::BTreeSet;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryControlFinding;
use fdai_http_runtime::serde::{Deserialize, Serialize};

use super::joined_alerts::{control, evidence, is_unknown, same_actor, target, Added};

/// After this long without a further finding the act is over.
const PAUSE_MS: i64 = 30 * 60 * 1_000;
/// An act that grew this much is told again at once.
const MUCH_GROWN: u64 = 4;
/// Growth of small numbers says little.
const MANY: u64 = 20;
/// Places that one alert remembers. A further one starts another alert.
const MAX_PLACES: usize = 50;
/// Places that the text names.
const NAMED: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// `ex-12`: many resources, whose resource groups are the places.
    Deletion,
    /// Refused attempts, which each reached nothing.
    Refused,
    /// The same reading of the same resource again.
    Reading,
}

fn number(f: &MandatoryControlFinding, key: &str) -> Option<u64> {
    evidence(f, key).and_then(|n| n.parse().ok())
}

fn kind_and_count(f: &MandatoryControlFinding) -> Option<(Kind, u64)> {
    if control(f) == "ex-12" {
        return Some((Kind::Deletion, number(f, "distinct_deletes_10m").unwrap_or(0)));
    }
    if let Some(count) = number(f, "recon_failed_attempts_10m") {
        return Some((Kind::Refused, count));
    }
    number(f, "count_10m").map(|count| (Kind::Reading, count))
}

/// Whether the rule behind this finding counts within a short time.
pub(super) fn is_counted(f: &MandatoryControlFinding) -> bool {
    kind_and_count(f).is_some()
}

fn list(f: &MandatoryControlFinding, key: &str) -> Vec<String> {
    let names = evidence(f, key).unwrap_or("").split(',');
    names.map(|n| n.trim().to_ascii_lowercase()).filter(|n| !n.is_empty()).collect()
}

/// Lowercase name of the resource group of the target.
fn group_of(f: &MandatoryControlFinding) -> Option<String> {
    let target = target(f);
    let parts: Vec<&str> = target.split('/').collect();
    parts.windows(2).find(|pair| pair[0] == "resourcegroups").map(|pair| pair[1].to_string())
}

fn last_name(f: &MandatoryControlFinding) -> String {
    target(f).rsplit('/').next().unwrap_or("").to_string()
}

/// The place that the alert already names as its target.
fn own_place(f: &MandatoryControlFinding, kind: Kind) -> String {
    if kind == Kind::Deletion { group_of(f).unwrap_or_else(|| last_name(f)) } else { last_name(f) }
}

fn places_of(f: &MandatoryControlFinding, kind: Kind) -> Vec<String> {
    let mut places = if kind == Kind::Deletion { list(f, "resource_groups") } else { Vec::new() };
    let own = own_place(f, kind);
    if !own.is_empty() && !places.contains(&own) {
        places.push(own);
    }
    places
}

fn subscriptions_of(f: &MandatoryControlFinding) -> Vec<String> {
    let named = list(f, "subscriptions");
    if named.is_empty() { vec![f.subscription_id.trim().to_ascii_lowercase()] } else { named }
}

/// First and last moment that the finding speaks about.
fn time_of(f: &MandatoryControlFinding) -> (i64, i64) {
    let start = evidence(f, "run_start_ms").and_then(|n| n.parse().ok()).unwrap_or(f.event_time_ms);
    (start.min(f.event_time_ms), f.event_time_ms)
}

/// The inventory's ID of a resource group.
fn group_id(subscription: &str, group: &str) -> String {
    crate::azure_inventory_observer::to_neutral_id(&format!("/subscriptions/{subscription}/resourceGroups/{group}"))
}

/// Resource groups of this finding that are marked as production.
fn production_of(f: &MandatoryControlFinding, kind: Kind, production: &BTreeSet<String>) -> Vec<String> {
    if production.is_empty() {
        return Vec::new();
    }
    let groups = if kind == Kind::Deletion { places_of(f, kind) } else { group_of(f).into_iter().collect() };
    let subscriptions = subscriptions_of(f);
    groups.into_iter().filter(|g| subscriptions.iter().any(|s| production.contains(&group_id(s, g)))).collect()
}

/// Adds what is not in the list yet. `true` when there was something.
fn extend(known: &mut Vec<String>, new: Vec<String>) -> bool {
    let before = known.len();
    for item in new {
        if !item.is_empty() && !known.contains(&item) {
            known.push(item);
        }
    }
    known.len() > before
}

/// What is known about an act that goes on, and how much of it the last message told.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(crate = "fdai_http_runtime::serde", default)]
pub(super) struct Course {
    start_ms: i64,
    last_ms: i64,
    /// The most in ten minutes.
    most: u64,
    /// Counts of earlier windows and the end of the last of them, then the count and end of the current
    /// one. They never overlap, so their sum is never more than what happened.
    earlier: u64,
    earlier_end_ms: i64,
    window: u64,
    window_end_ms: i64,
    total: u64,
    told: u64,
    places: Vec<String>,
    /// Service accounts that did a part of the act for its actor.
    helpers: Vec<String>,
    addresses: Vec<String>,
    subscriptions: Vec<String>,
    production: Vec<String>,
}

impl Course {
    /// `None` for a finding that no counting rule made.
    pub(super) fn of(first: &MandatoryControlFinding, production: &BTreeSet<String>) -> Option<Self> {
        let mut course = Self { start_ms: i64::MAX, ..Self::default() };
        kind_and_count(first)?;
        course.add(first, production);
        course.tell();
        Some(course)
    }

    /// The last message says everything that is known now.
    pub(super) fn tell(&mut self) {
        self.told = self.total;
    }

    pub(super) const fn last_ms(&self) -> i64 {
        self.last_ms
    }

    /// Whether an event at `at` is the newest one, or one of before that was read late.
    pub(super) const fn has_event_at(&self, at: i64) -> bool {
        at <= self.last_ms && at >= self.start_ms.saturating_sub(PAUSE_MS)
    }

    /// Whether `new` is about the act that `first` began.
    pub(super) fn goes_on_with(&self, first: &MandatoryControlFinding, new: &MandatoryControlFinding) -> bool {
        let (Some((kind, _)), Some((new_kind, _))) = (kind_and_count(first), kind_and_count(new)) else {
            return false;
        };
        let (from, until) = time_of(new);
        let address = new.source_ip.trim();
        let is_same_reading = || {
            // The address is compared below, so a learned one is no difference.
            let said = |f: &MandatoryControlFinding| {
                let mut said = super::dispatch_log::statements(f);
                said.retain(|s| !s.starts_with("new_ip="));
                said
            };
            target(first) == target(new) && said(first) == said(new)
        };
        let new_places = places_of(new, kind).into_iter().filter(|p| !self.places.contains(p)).count();
        kind == new_kind
            && first.control_id == new.control_id
            && !is_unknown(&new.actor)
            && same_actor(first, new)
            && subscriptions_of(new).iter().all(|s| self.subscriptions.contains(s))
            && (address.is_empty() || self.addresses.is_empty() || self.addresses.iter().any(|a| a == address))
            && from <= self.last_ms.saturating_add(PAUSE_MS)
            && until >= self.start_ms.saturating_sub(PAUSE_MS)
            && (kind != Kind::Reading || is_same_reading())
            && (new_places == 0 || self.places.len() + new_places <= MAX_PLACES)
    }

    pub(super) fn add(&mut self, f: &MandatoryControlFinding, production: &BTreeSet<String>) -> Added {
        let Some((kind, count)) = kind_and_count(f) else {
            return Added::Nothing;
        };
        let before = (self.most, self.total);
        let (from, until) = time_of(f);
        self.start_ms = self.start_ms.min(from);
        self.last_ms = self.last_ms.max(until);
        let window_start = f.event_time_ms.saturating_sub(10 * 60 * 1_000);
        if self.window > 0 && window_start > self.window_end_ms {
            self.earlier = self.earlier.saturating_add(self.window);
            self.earlier_end_ms = self.window_end_ms;
            self.window = 0;
        }
        if count > self.window && window_start > self.earlier_end_ms {
            self.window = count;
            self.window_end_ms = f.event_time_ms;
        }
        self.most = self.most.max(count);
        let run = number(f, "run_deletes").unwrap_or(0);
        self.total = self.total.max(self.earlier.saturating_add(self.window)).max(run);

        let was_in_production = !self.production.is_empty();
        extend(&mut self.subscriptions, subscriptions_of(f));
        extend(&mut self.addresses, vec![f.source_ip.trim().to_string()]);
        extend(&mut self.production, production_of(f, kind, production));
        let is_elsewhere = extend(&mut self.places, places_of(f, kind));
        let has_helper = extend(&mut self.helpers, list(f, "also_by"));

        let reached_production = !was_in_production && !self.production.is_empty();
        if reached_production || self.total >= self.told.saturating_mul(MUCH_GROWN).max(MANY) && self.total > self.told {
            self.tell();
            Added::Again
        } else if is_elsewhere || has_helper {
            Added::News
        } else if before != (self.most, self.total) {
            Added::Detail
        } else {
            Added::Nothing
        }
    }

    /// The alert about the whole act: the finding that began it, with the numbers and places of today.
    pub(super) fn alert(&self, first: &MandatoryControlFinding) -> MandatoryControlFinding {
        let mut out = first.clone();
        let Some((kind, told_first)) = kind_and_count(first) else {
            return out;
        };
        let own = own_place(first, kind);
        let others: Vec<&str> = self.places.iter().filter(|p| **p != own).map(String::as_str).collect();
        let named = |names: &[&str]| {
            let shown = names.iter().take(NAMED).copied().collect::<Vec<_>>().join(", ");
            let hidden = names.len().saturating_sub(NAMED);
            if hidden == 0 { shown } else { format!("{shown} 외 {hidden}곳") }
        };
        let internal = ["resource_groups=", "run_start_ms=", "run_deletes=", "also_by="];
        out.evidence.retain(|e| !internal.iter().any(|key| e.starts_with(key)));
        let is_deletion = kind == Kind::Deletion;
        if is_deletion && self.most > told_first {
            out.title_en = format!("One caller deleted {} distinct resources within 10 minutes", self.most);
            out.title_ko = format!("한 호출자가 10분 안에 서로 다른 리소스 {}개를 삭제했습니다.", self.most);
        }
        if !others.is_empty() {
            let (text, key) = if is_deletion {
                ("다른 리소스 그룹에서도 삭제했습니다", "also_deleted_in")
            } else {
                ("다른 리소스에도 시도했습니다", "also_attempted_on")
            };
            out.title_ko.push_str(&format!(" {text}: {}.", named(&others)));
            out.evidence.push(format!("{key}={}", others.join(",")));
        }
        if self.most > told_first {
            let key = if is_deletion { "most_deletes_10m" } else { "most_calls_10m" };
            out.evidence.push(format!("{key}={}", self.most));
        }
        if self.total > self.most {
            let (text, key) = match kind {
                Kind::Deletion => (format!("이어진 삭제를 모두 합하면 {}개입니다", self.total), "total_deletes"),
                Kind::Refused => (format!("이어진 시도를 모두 합하면 {}회입니다", self.total), "total_calls"),
                Kind::Reading => (format!("이어진 조회를 모두 합하면 {}회입니다", self.total), "total_calls"),
            };
            out.title_ko.push_str(&format!(" {text}."));
            out.evidence.push(format!("{key}={}", self.total));
        }
        if !self.helpers.is_empty() {
            out.title_ko.push_str(" 이 삭제에 딸려 서비스 계정이 지운 것도 포함합니다.");
            out.evidence.push(format!("also_deleted_by={}", self.helpers.join(",")));
        }
        if !self.production.is_empty() {
            let groups: Vec<&str> = self.production.iter().map(String::as_str).collect();
            out.title_ko.push_str(&format!(" 운영 환경으로 표시된 리소스 그룹: {}.", named(&groups)));
            out.evidence.push(format!("production_groups={}", groups.join(",")));
        }
        out
    }
}
