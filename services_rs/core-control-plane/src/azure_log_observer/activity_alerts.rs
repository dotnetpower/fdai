// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Which events of a read raise an alert, and how people hear about them.
//!
//! One operation raises one alert, although Azure can log its end twice and a read returns it again.
//! After a stop many alerts are due at once. Only one critical alert of each kind gets a message of its
//! own then, and one message sums up the rest.

use super::activity_window::{Gap, Why};
use super::{install_roles, sha256_hex, ActivityLogEventItem, ActivityLogOutcome};
use crate::azure_log_observer_telemetry::{build_admin_alerts_from_activity_candidates, ActivityAlertCandidate};
use crate::realtime_admin_alert_bridge::{
    dispatch_beside_webhooks, dispatch_realtime_admin_alerts, AdminAlertSignal, MAX_ADMIN_ALERTS_PER_CALL,
};
use crate::operational_alert_dispatcher::alert_mutes::ActiveMutes;
use std::collections::{BTreeMap, HashMap, HashSet};

/// So few alerts are easier to read one by one.
const FEW: usize = 3;
/// Messages of their own after one stop. More critical alerts come first in the shared message.
const MAX_OWN: usize = 10;
/// Lines of the shared message.
const MAX_LINES: usize = 10;

/// One event that raised an alert.
#[derive(Clone, Debug)]
pub(super) struct Raised {
    pub(super) scope: String,
    pub(super) key: String,
    pub(super) at_ms: i64,
}

/// A threat that is stored as an alert of its own.
#[derive(Clone, Debug)]
pub(super) struct Threat {
    pub(super) key: String,
    /// `false` when the shared message names it.
    pub(super) sends_message: bool,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Alerts {
    pub(super) raised: Vec<Raised>,
    /// New threats by the ID of their event.
    pub(super) threats: HashMap<String, Threat>,
    /// Roles that the installation of FDAI gave, by the ID of their event. One low alert tells about them.
    pub(super) installed: HashMap<String, String>,
    /// Late alerts with a message of their own.
    pub(super) told_apart: usize,
    /// Late alerts for the shared message at the end of a gap that takes several reads, by scope.
    pub(super) held: BTreeMap<String, usize>,
    messages: Vec<AdminAlertSignal>,
    /// The stored alert reaches the webhooks and the mail, so these go to the other channels only.
    beside: Vec<AdminAlertSignal>,
}

impl Alerts {
    pub(super) fn send(&self) {
        for some in self.messages.chunks(MAX_ADMIN_ALERTS_PER_CALL) {
            let _ = dispatch_realtime_admin_alerts(some);
        }
        for some in self.beside.chunks(MAX_ADMIN_ALERTS_PER_CALL) {
            dispatch_beside_webhooks(some);
        }
    }
}

struct Late<'a> {
    event: &'a ActivityLogEventItem,
    key: String,
    signal: AdminAlertSignal,
    gap: Gap,
    is_threat: bool,
    /// Azure reported the end of this outage.
    is_over: bool,
}

/// The same for every record of one operation.
pub(super) fn key_of(event: &ActivityLogEventItem) -> String {
    let id = if event.correlation_id.is_empty() {
        event.event_id.clone()
    } else {
        format!("{}\n{}\n{}", event.correlation_id, event.operation, event.resource_id).to_ascii_lowercase()
    };
    sha256_hex(format!("{}\n{id}", event.scope_ref).as_bytes())[..24].to_string()
}

pub(super) fn signal_of(event: &ActivityLogEventItem) -> Option<AdminAlertSignal> {
    build_admin_alerts_from_activity_candidates(&[ActivityAlertCandidate {
        event_id: &event.event_id,
        operation: &event.operation,
        operation_status: &event.operation_status,
        resource_id: &event.resource_id,
        resource_type: &event.resource_type,
        scope_ref: &event.scope_ref,
        level: &event.level,
        caller: &event.caller,
        caller_ip: &event.caller_ip,
        user_agent: &event.user_agent,
    }])
    .pop()
}

pub(super) fn plan(read: &ActivityLogOutcome, mutes: &ActiveMutes) -> Alerts {
    let mut alerts = Alerts::default();
    let (mut late, mut again) = (Vec::new(), Vec::new());
    let mut seen = HashSet::new();
    let mut ended: HashMap<&str, &str> = HashMap::new();
    let ends = read.events.iter().filter(|event| {
        let operation = event.operation.to_ascii_lowercase();
        operation.starts_with("microsoft.resourcehealth/") && operation.contains("/resolved/")
    });
    for event in ends {
        let last = ended.entry(event.resource_id.as_str()).or_default();
        *last = event.timestamp.as_str().max(last);
    }
    for event in read.events.iter().filter(|event| event.raises_alerts()) {
        let is_threat = !event.threat_hits().is_empty();
        let signal = signal_of(event);
        if !is_threat && signal.is_none() {
            continue;
        }
        let window = read.windows.by_scope.get(&event.scope_ref);
        let at_ms = crate::subscription_shield_collector::parse_iso8601_utc_ms(&event.timestamp)
            .or(window.map(|window| window.read_to))
            .unwrap_or_default();
        if let Some(key) = install_roles::key_of(event) {
            // Also when the start of the request is no longer in this read.
            if window.is_some_and(|window| window.alerted.contains_key(&key)) {
                continue;
            }
            // A read that did not have the start yet may have raised the usual alert.
            let is_told = window.is_some_and(|window| window.alerted.contains_key(&key_of(event)));
            if install_roles::is_installed(event) && !is_told {
                alerts.raised.push(Raised { scope: event.scope_ref.clone(), key: key.clone(), at_ms });
                alerts.installed.insert(event.event_id.clone(), key);
                continue;
            }
        }
        let key = key_of(event);
        if window.is_some_and(|window| window.alerted.contains_key(&key)) || !seen.insert(key.clone()) {
            continue;
        }
        alerts.raised.push(Raised { scope: event.scope_ref.clone(), key: key.clone(), at_ms });
        let gap = window.and_then(|window| window.gap_at(at_ms));
        if is_threat {
            let sends_message = gap.is_none();
            alerts.threats.insert(event.event_id.clone(), Threat { key: key.clone(), sends_message });
        }
        let Some(mut signal) = signal else { continue };
        if !is_threat && mutes.covers_change(&event.operation, &event.caller, &event.resource_id, &signal.severity) {
            continue;
        }
        let is_over = signal.dedup_key.starts_with("activity-outage:")
            && ended.get(event.resource_id.as_str()).is_some_and(|end| *end > event.timestamp.as_str());
        if let Some(inbox_key) = read.windows.maybe_told.get(&key) {
            // The same record as before the update, and not a second one.
            signal.dedup_key.clone_from(inbox_key);
            let gap = Gap { since_ms: at_ms, until_ms: at_ms, why: Why::Updated, goes_on: false, is_rest: false };
            again.push(Late { event, key, signal, gap, is_threat, is_over });
            continue;
        }
        match gap {
            Some(gap) => late.push(Late { event, key, signal, gap, is_threat, is_over }),
            None if is_threat => alerts.beside.push(signal),
            None => alerts.messages.push(signal),
        }
    }
    let told_before = read.windows.by_scope.values().filter(|window| window.gap.is_some()).map(|window| window.told_apart).max();
    alerts.add_late(late, told_before.unwrap_or_default());
    alerts.add_held(read);
    alerts.add_again(again);
    alerts
}

/// The same act of the same person, or an outage of one resource.
fn kind_of(event: &ActivityLogEventItem, signal: &AdminAlertSignal) -> (String, String) {
    let is_outage = signal.dedup_key.starts_with("activity-outage:");
    (event.operation.to_ascii_lowercase(), if is_outage { event.resource_id.clone() } else { event.caller.to_ascii_lowercase() })
}

impl Alerts {
    /// What the version before an update may have told people.
    fn add_again(&mut self, mut again: Vec<Late<'_>>) {
        if again.len() > FEW {
            self.messages.push(shared_message(&again, 0));
            return;
        }
        again.iter_mut().for_each(say_late);
        self.messages.extend(again.into_iter().map(|one| one.signal));
    }

    fn add_late(&mut self, mut late: Vec<Late<'_>>, told_before: usize) {
        let is_few = late.len() <= FEW;
        // The newest of the critical ones first.
        late.sort_by(|a, b| {
            let rank = |one: &Late<'_>| (one.is_over, one.signal.severity != "critical");
            rank(a).cmp(&rank(b)).then_with(|| b.event.timestamp.cmp(&a.event.timestamp))
        });
        // A long gap takes several reads, and they share the limit.
        let most = MAX_OWN.saturating_sub(told_before);
        let mut kinds = HashSet::new();
        let mut shared = Vec::new();
        for mut one in late {
            let is_apart = is_few || one.signal.severity == "critical" && kinds.insert(kind_of(one.event, &one.signal));
            if one.is_over || self.told_apart >= most || !is_apart {
                shared.push(one);
                continue;
            }
            self.told_apart += 1;
            say_late(&mut one);
            if one.is_threat {
                if let Some(threat) = self.threats.values_mut().find(|threat| threat.key == one.key) {
                    threat.sends_message = true;
                }
                self.beside.push(one.signal);
            } else {
                self.messages.push(one.signal);
            }
        }
        // A long gap takes many reads. The first message is about its newest part, and one more follows at the end.
        shared.retain(|one| {
            let waits = one.gap.is_rest && one.gap.goes_on;
            if waits {
                *self.held.entry(one.event.scope_ref.clone()).or_default() += 1;
            }
            !waits
        });
        if shared.is_empty() {
            return;
        }
        self.messages.push(shared_message(&shared, self.told_apart));
    }

    /// The end of a gap whose reads held alerts back.
    fn add_held(&mut self, read: &ActivityLogOutcome) {
        for (scope, window) in &read.windows.by_scope {
            let Some(gap) = window.gap.filter(|gap| !gap.goes_on && window.held > 0) else { continue };
            let (count, until) = (window.held, minute_of(gap.until_ms));
            let (ko, en) = if gap.why == Why::Stopped { ("FDAI가 멈춘 동안", "while FDAI was stopped") } else { ("기록을 읽지 못한 동안", "while the Activity Log could not be read") };
            self.messages.push(AdminAlertSignal {
                dedup_key: format!("activity-late-rest:{scope}:{}", gap.until_ms),
                source: String::from("azure_log_observer"),
                severity: String::from("high"),
                scope: scope.clone(),
                title: format!("{count} more event{} {en}", if count == 1 { "" } else { "s" }),
                body: format!("The log of that time is now read up to {until} (UTC) | Live monitoring in the Console has each of them"),
                korean: Some((format!("{ko} 생긴 일 {count}건 더"), format!("그동안의 기록을 {until}(UTC)까지 모두 읽었습니다 | 하나하나의 내용은 콘솔의 실시간 모니터링에 있습니다"))),
                recommended_action: String::from("review_what_happened_while_stopped"),
                target: String::new(),
                requires_hil_approval: false,
            });
        }
    }
}

const TOLD_BEFORE: (&str, &str) = (
    "업데이트 전에 이미 알렸을 수 있지만, 전달됐는지 확인할 수 없어 다시 알립니다",
    "FDAI may have sent this before its update, but nothing shows that it arrived, so it is sent again",
);

/// `2026-12-29 14:20`
fn minute(iso: &str) -> String {
    iso.get(..16).unwrap_or(iso).replace('T', " ")
}

fn minute_of(ms: i64) -> String {
    minute(&crate::mandatory_monitoring_observer::collectors::format_iso_utc(ms))
}

fn say_late(one: &mut Late<'_>) {
    let at = minute(&one.event.timestamp);
    let (ko, en) = match one.gap.why {
        Why::Stopped => ("FDAI가 멈춘 동안 생겨 늦게 알립니다", "FDAI was stopped then, so this alert is late"),
        Why::Unread => ("기록을 읽지 못한 동안 생겨 늦게 알립니다", "The log could not be read then, so this alert is late"),
        Why::Updated => TOLD_BEFORE,
    };
    one.signal.body.push_str(&format!(" | Time (UTC): {at}. {en}."));
    if let Some((_, body)) = &mut one.signal.korean {
        body.push_str(&format!(" | 생긴 시각(UTC): {at}. {ko}."));
    }
}

/// What happened to a resource, in Korean and English.
fn verb(one: &Late<'_>) -> (&'static str, &'static str) {
    let operation = one.event.operation.to_ascii_lowercase();
    if one.is_over {
        ("장애(이미 끝남)", "outage, already over")
    } else if one.signal.dedup_key.starts_with("activity-outage:") {
        ("장애", "outage")
    } else if operation.ends_with("/delete") {
        ("삭제", "deleted")
    } else if operation.ends_with("/write") {
        ("생성 또는 변경", "created or changed")
    } else if operation.contains("listkeys") {
        ("키 조회", "keys read")
    } else {
        ("작업 실행", "action run")
    }
}

/// What an operation works on, in Korean and English.
fn object(operation: &str) -> (String, String) {
    let operation = operation.trim_end_matches("/action");
    let kind = operation.rsplit('/').nth(1).unwrap_or(operation);
    let known = match kind.to_ascii_lowercase().as_str() {
        "roleassignments" => ("권한 할당", "role assignment"),
        "roledefinitions" => ("권한 정의", "role definition"),
        "policyassignments" => ("정책 할당", "policy assignment"),
        "policyexemptions" => ("정책 예외", "policy exemption"),
        "diagnosticsettings" => ("진단 설정", "diagnostic setting"),
        "networksecuritygroups" => ("네트워크 보안 그룹", "network security group"),
        "azurefirewalls" => ("Azure 방화벽", "Azure Firewall"),
        "storageaccounts" => ("스토리지 계정", "storage account"),
        "virtualmachines" => ("가상 머신", "virtual machine"),
        "virtualmachinescalesets" => ("가상 머신 확장 집합", "virtual machine scale set"),
        "flexibleservers" => ("PostgreSQL 서버", "PostgreSQL server"),
        "agentpools" => ("AKS 노드 풀", "AKS node pool"),
        "vaults" => ("Key Vault", "key vault"),
        "accounts" => ("AI 계정", "AI account"),
        "deployments" => ("AI 모델 배포", "AI model deployment"),
        "healthevent" => ("리소스", "resource"),
        _ => (kind, kind),
    };
    (known.0.to_string(), known.1.to_string())
}

/// Names that people gave. An assignment has an ID for a name, which says nothing.
fn names(of: &[&Late<'_>]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for one in of {
        let name = one.event.resource_id.rsplit('/').next().unwrap_or_default();
        let is_id = name.len() >= 32 && name.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        if !is_id && !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
        if names.len() == 3 {
            break;
        }
    }
    names.join(", ")
}

/// One message about everything that has none of its own.
fn shared_message(shared: &[Late<'_>], own: usize) -> AdminAlertSignal {
    let since = shared.iter().map(|one| one.gap.since_ms).min().unwrap_or_default();
    let until = shared.iter().map(|one| one.gap.until_ms).max().unwrap_or_default();
    let scopes: HashSet<&str> = shared.iter().map(|one| one.event.scope_ref.as_str()).collect();
    let count = shared.len();
    let is_all = |why: Why| shared.iter().all(|one| one.gap.why == why);
    let is_again = is_all(Why::Updated);
    let newest = shared.iter().map(|one| minute(&one.event.timestamp)).max().unwrap_or_default();
    let (from, to) = (minute_of(since), minute_of(until).max(newest));

    // One line for each kind of act: what is critical first, then what happened most.
    let mut groups: BTreeMap<((&str, &str), String), Vec<&Late<'_>>> = BTreeMap::new();
    for one in shared {
        groups.entry((verb(one), one.event.operation.to_ascii_lowercase())).or_default().push(one);
    }
    let mut groups: Vec<_> = groups.into_values().collect();
    groups.sort_by_key(|of| (of[0].is_over, of[0].signal.severity != "critical", std::cmp::Reverse(of.len())));
    let mut ko = vec![format!("{from}부터 {to}까지(UTC) 생긴 일입니다")];
    let mut en = vec![format!("This happened from {from} to {to} (UTC)")];
    if is_again {
        ko.push(TOLD_BEFORE.0.to_string());
        en.push(TOLD_BEFORE.1.to_string());
    }
    if own > 0 {
        ko.push(format!("위험이 큰 {own}건은 따로 알렸습니다"));
        en.push(format!("{own} critical ones have a message of their own"));
    }
    for of in groups.iter().take(MAX_LINES) {
        let ((verb_ko, verb_en), (object_ko, object_en)) = (verb(of[0]), object(&of[0].event.operation));
        let (times, names) = (of.len(), names(of));
        let names = if names.is_empty() { names } else { format!(" ({names})") };
        ko.push(format!("{object_ko} {verb_ko}: {times}건{names}"));
        en.push(format!("{object_en} {verb_en}: {times}{names}"));
    }
    if let Some(more) = groups.len().checked_sub(MAX_LINES).filter(|more| *more > 0) {
        ko.push(format!("그 밖에 {more}가지가 더 있습니다"));
        en.push(format!("{more} more kinds"));
    }
    if shared.iter().any(|one| one.gap.goes_on) {
        ko.push(String::from("그동안의 기록을 아직 읽고 있어 더 알릴 수 있습니다"));
        en.push(String::from("The log of that time is still being read, so more can follow"));
    }
    ko.push(String::from("하나하나의 내용은 콘솔의 실시간 모니터링에 있습니다"));
    en.push(String::from("Live monitoring in the Console has each of them"));
    let (title, title_ko) = if is_again {
        (format!("{count} events shortly before the update of FDAI"), format!("FDAI 업데이트 직전에 생긴 일 {count}건"))
    } else if is_all(Why::Stopped) {
        (format!("{count} events while FDAI was stopped"), format!("FDAI가 멈춘 동안 생긴 일 {count}건"))
    } else {
        (format!("{count} events while the Activity Log could not be read"), format!("기록을 읽지 못한 동안 생긴 일 {count}건"))
    };
    let has_critical = shared.iter().any(|one| one.signal.severity == "critical" && !one.is_over);
    AdminAlertSignal {
        dedup_key: format!("activity-late:{since}:{until}"),
        source: String::from("azure_log_observer"),
        severity: String::from(if has_critical { "critical" } else { "high" }),
        scope: if scopes.len() == 1 { scopes.into_iter().next().unwrap_or_default().to_string() } else { String::new() },
        title,
        body: en.join(" | "),
        korean: Some((title_ko, ko.join(" | "))),
        recommended_action: String::from("review_what_happened_while_stopped"),
        target: String::new(),
        requires_hil_approval: false,
    }
}

#[cfg(test)]
#[path = "activity_alerts_tests.rs"]
mod tests;
