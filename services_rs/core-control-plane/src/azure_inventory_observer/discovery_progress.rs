// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Progress of the first discovery of an installation, for the Console.
//!
//! The observer fills this while it reads Azure for the first time. It lives in memory only and
//! grants nothing: an installation that already completed a deep scan reports `none`, and so does
//! a restarted process. Counts come from Azure answers, never from an estimate of the sizes.

use super::outcome::{FailureKind, ObserverFailure};
use super::part1_resourcetyperule::{RESOURCE_TYPES_YAML, SyncLane};
use super::scope_proxy::{
    extract_jwt_claim_str, normalize_arm_subscription_for_proxy, pending_subscriptions,
};
use super::{
    current_unix_ms, extract_resource_group_from_arm_id, json, list_arm_paginated,
    pg_quote_literal, query_arg_paginated, resolve_neutral_resource_type,
    scope_prefix_for_subscription, AzureInventoryObserverState, AtomicBool, BTreeMap, Deserialize,
    Duration, HashMap, Ordering, PgConnectionConfig, PgWireClient, ProjectedLink, Value, OBSERVER_STATUS_KV_KEY,
};
use fdai_http_runtime::axum::{extract::{Query, State}, http::StatusCode, response::IntoResponse};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

/// How long the finished result stays available for a Console opened after the installation.
const KEEP_FINISHED_MS: i64 = 24 * 60 * 60 * 1_000;
/// The rule check runs in another worker. Past this, the discovery is finished without it.
const RULE_CHECK_WAIT_MS: i64 = 3 * 60 * 1_000;
/// Resources named per subscription. Counts stay exact above it.
const MAX_NAMED_RESOURCES: usize = 10_000;
const MAX_RESOURCES_PER_ANSWER: usize = 2_000;
const PREPARE_LIMIT: Duration = Duration::from_secs(10);
/// An installation that Resource Graph never answers finishes no deep scan. After this many cycles
/// it is not a new installation, whatever it could read.
const SETTLED_AFTER_CYCLES: u32 = 20;
const COUNT_KQL: &str = "Resources | summarize found = count() by subscriptionId, resourceGroup";

/// Share of the whole discovery that is done when a stage starts and ends.
const RESOURCES_SPAN: (f64, f64) = (0.12, 0.25);
const RELATIONS_SPAN: (f64, f64) = (0.25, 0.95);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Checking,
    Resources,
    Relations,
    Rules,
    Done,
}

impl Stage {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Checking => "checking",
            Self::Resources => "resources",
            Self::Relations => "relations",
            Self::Rules => "rules",
            Self::Done => "done",
        }
    }
}

/// The parts of a deep scan, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RelationStep {
    Groups,
    Resources,
    Access,
    Changes,
    Security,
    InheritedAccess,
    Settings,
    Saving,
}

impl RelationStep {
    const ALL: [Self; 8] = [
        Self::Groups,
        Self::Resources,
        Self::Access,
        Self::Changes,
        Self::Security,
        Self::InheritedAccess,
        Self::Settings,
        Self::Saving,
    ];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Groups => "groups",
            Self::Resources => "details",
            Self::Access => "access",
            Self::Changes => "changes",
            Self::Security => "security",
            Self::InheritedAccess => "inherited_access",
            Self::Settings => "settings",
            Self::Saving => "saving",
        }
    }

    /// Measured seconds of each part, which is how much of the bar the part gets.
    const fn weight(self) -> f64 {
        match self {
            Self::Groups | Self::Resources | Self::Changes => 1.0,
            Self::Access => 1.5,
            Self::InheritedAccess => 0.5,
            Self::Security => 4.0,
            Self::Settings | Self::Saving => 6.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScanStatus {
    Waiting,
    Scanning,
    Done,
    /// Core's identity may not read this subscription.
    Denied,
    Failed,
}

impl ScanStatus {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Scanning => "scanning",
            Self::Done => "done",
            Self::Denied => "denied",
            Self::Failed => "failed",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RuleCheck {
    /// This process runs no rule check.
    Off,
    Waiting,
    Running,
    Done(usize),
    Failed,
}

struct Item {
    name: String,
    neutral_type: String,
    location: String,
    group: usize,
}

struct Group {
    name: String,
    expected: Option<usize>,
    found: usize,
}

struct Subscription {
    id: String,
    name: Option<String>,
    status: ScanStatus,
    reason: Option<String>,
    expected: Option<usize>,
    found: usize,
    started_ms: Option<i64>,
    finished_ms: Option<i64>,
    /// Grows when `items` starts over, so a reader drops what it has.
    reading: u32,
    groups: Vec<Group>,
    group_index: HashMap<String, usize>,
    items: Vec<Item>,
    categories: [usize; CATEGORIES.len()],
    links: BTreeMap<String, usize>,
}

impl Subscription {
    fn new(id: &str, name: Option<String>, status: ScanStatus) -> Self {
        Self {
            id: id.to_string(),
            name,
            status,
            reason: None,
            expected: None,
            found: 0,
            started_ms: None,
            finished_ms: None,
            reading: 0,
            groups: Vec::new(),
            group_index: HashMap::new(),
            items: Vec::new(),
            categories: [0; CATEGORIES.len()],
            links: BTreeMap::new(),
        }
    }

    fn group(&mut self, name: &str) -> usize {
        let key = name.to_ascii_lowercase();
        if let Some(index) = self.group_index.get(&key) {
            return *index;
        }
        self.groups.push(Group { name: name.to_string(), expected: None, found: 0 });
        self.group_index.insert(key, self.groups.len() - 1);
        self.groups.len() - 1
    }

    /// Drops what an unfinished reading found. The expected counts stay.
    fn start_over(&mut self) {
        if self.found > 0 {
            self.reading += 1;
        }
        self.found = 0;
        self.items.clear();
        self.categories = [0; CATEGORIES.len()];
        for group in &mut self.groups {
            group.found = 0;
        }
    }
}

struct Run {
    started_ms: i64,
    stage: Stage,
    stage_started_ms: i64,
    finished_ms: Option<i64>,
    saving: bool,
    problem: Option<String>,
    /// Object ID of Core's identity, and whether it is an application.
    identity: Option<(String, bool)>,
    subscriptions: Vec<Subscription>,
    index: HashMap<String, usize>,
    scopes: HashMap<String, usize>,
    relation_step: Option<RelationStep>,
    rows_read: usize,
    rows_total: Option<usize>,
    relations_partial: bool,
    rule_check: RuleCheck,
}

enum Tracking {
    /// The database did not say yet whether this installation finished a deep scan.
    Unknown,
    NotNeeded,
    Run(Box<Run>),
}

/// Shared handle. Every method is a no-op unless a first discovery is being tracked.
#[derive(Clone)]
pub struct DiscoveryProgress {
    tracking: Arc<Mutex<Tracking>>,
    checks_rules: Arc<AtomicBool>,
}

impl Default for DiscoveryProgress {
    fn default() -> Self {
        Self { tracking: Arc::new(Mutex::new(Tracking::Unknown)), checks_rules: Arc::default() }
    }
}

/// Resource groups of the display, in display order.
const CATEGORIES: [&str; 5] = ["compute", "network", "data", "security", "other"];

fn category_of(neutral_type: &str) -> usize {
    static BY_TYPE: OnceLock<HashMap<&'static str, usize>> = OnceLock::new();
    let map = BY_TYPE.get_or_init(|| {
        let mut map = HashMap::new();
        let mut current = None;
        for line in RESOURCE_TYPES_YAML.lines().map(str::trim) {
            if let Some(id) = line.strip_prefix("- id:") {
                current = Some(id.trim());
            } else if let Some(category) = line.strip_prefix("category:") {
                if let Some(id) = current.take() {
                    map.insert(id, match category.trim() {
                        "compute" => 0,
                        "network" => 1,
                        "database" | "storage" => 2,
                        "security" => 3,
                        _ => 4,
                    });
                }
            }
        }
        map
    });
    map.get(neutral_type).copied().unwrap_or(CATEGORIES.len() - 1)
}

fn text<'a>(row: &'a Value, field: &str) -> &'a str {
    row.get(field).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

impl Run {
    fn new(now_ms: i64) -> Self {
        Self {
            started_ms: now_ms,
            stage: Stage::Checking,
            stage_started_ms: now_ms,
            finished_ms: None,
            saving: false,
            problem: None,
            identity: None,
            subscriptions: Vec::new(),
            index: HashMap::new(),
            scopes: HashMap::new(),
            relation_step: None,
            rows_read: 0,
            rows_total: None,
            relations_partial: false,
            rule_check: RuleCheck::Off,
        }
    }

    fn enter(&mut self, stage: Stage, now_ms: i64) {
        self.stage = stage;
        self.stage_started_ms = now_ms;
        if stage == Stage::Done {
            self.finished_ms = Some(now_ms);
        }
    }

    fn add(&mut self, id: &str, name: Option<String>, status: ScanStatus) {
        let key = id.to_ascii_lowercase();
        if let Some(index) = self.index.get(&key) {
            let known = &mut self.subscriptions[*index];
            known.name = name.or_else(|| known.name.take());
            return;
        }
        self.scopes.insert(scope_prefix_for_subscription(id), self.subscriptions.len());
        self.index.insert(key, self.subscriptions.len());
        self.subscriptions.push(Subscription::new(id, name, status));
    }

    fn open_subscription(&mut self, id: &str) -> Option<&mut Subscription> {
        let index = *self.index.get(&id.to_ascii_lowercase())?;
        let found = &mut self.subscriptions[index];
        (found.status != ScanStatus::Done).then_some(found)
    }

    fn finish_overdue_rule_check(&mut self, now_ms: i64) {
        if self.stage == Stage::Rules && now_ms - self.stage_started_ms > RULE_CHECK_WAIT_MS {
            self.enter(Stage::Done, now_ms);
        }
    }

    /// Resources expected in the subscriptions Core can read. `None` when Azure did not say.
    fn expected(&self) -> Option<usize> {
        self.subscriptions
            .iter()
            .filter(|s| !matches!(s.status, ScanStatus::Denied | ScanStatus::Failed))
            .map(|s| s.expected)
            .sum()
    }

    /// Done share of the current stage, from 0 to 1.
    fn stage_share(&self) -> f64 {
        let part = |done: usize, all: usize| (done as f64 / all.max(1) as f64).min(1.0);
        match self.stage {
            Stage::Checking | Stage::Rules => 0.0,
            Stage::Resources => {
                let found: usize = self.subscriptions.iter().map(|s| s.found).sum();
                let ended = self
                    .subscriptions
                    .iter()
                    .filter(|s| !matches!(s.status, ScanStatus::Waiting | ScanStatus::Scanning))
                    .count();
                match self.expected() {
                    Some(expected) if expected > 0 => part(found, expected),
                    _ => part(ended, self.subscriptions.len()),
                }
            }
            Stage::Relations => {
                let step = self.relation_step.unwrap_or(RelationStep::Groups);
                let all: f64 = RelationStep::ALL.iter().map(|s| s.weight()).sum();
                let before: f64 =
                    RelationStep::ALL.iter().take_while(|s| **s != step).map(|s| s.weight()).sum();
                let inside = match (step, self.rows_total) {
                    (RelationStep::Resources, Some(total)) => part(self.rows_read, total),
                    _ => 0.0,
                };
                (before + inside * step.weight()) / all
            }
            Stage::Done => 1.0,
        }
    }

    /// Done share of the whole discovery, from 0 to 1.
    fn share(&self) -> f64 {
        let (from, to) = match self.stage {
            Stage::Checking => (0.0, RESOURCES_SPAN.0),
            Stage::Resources => RESOURCES_SPAN,
            Stage::Relations => RELATIONS_SPAN,
            Stage::Rules | Stage::Done => (RELATIONS_SPAN.1, 1.0),
        };
        from + (to - from) * self.stage_share()
    }

    fn step(&self) -> &'static str {
        match self.stage {
            Stage::Resources if self.saving => "saving",
            Stage::Relations => self.relation_step.unwrap_or(RelationStep::Groups).as_str(),
            _ => "",
        }
    }

    fn board(&self, now_ms: i64) -> Value {
        let subscriptions: Vec<Value> = self
            .subscriptions
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "status": s.status.as_str(),
                    "reason": s.reason,
                    "found": s.found,
                    "expected": s.expected,
                    "groups": s.groups.len(),
                    "categories": s.categories,
                    "started_ms": s.started_ms,
                    "finished_ms": s.finished_ms,
                })
            })
            .collect();
        let relations: usize = self.subscriptions.iter().flat_map(|s| s.links.values()).sum();
        let (rule_state, rules_checked) = match self.rule_check {
            RuleCheck::Off => ("off", None),
            RuleCheck::Waiting => ("waiting", None),
            RuleCheck::Running => ("running", None),
            RuleCheck::Done(count) => ("done", Some(count)),
            RuleCheck::Failed => ("failed", None),
        };
        json!({
            "state": if self.stage == Stage::Done { "complete" } else { "running" },
            "id": self.started_ms,
            "now_ms": now_ms,
            "started_ms": self.started_ms,
            "finished_ms": self.finished_ms,
            "stage": self.stage.as_str(),
            "step": self.step(),
            "stage_share": self.stage_share(),
            "share": self.share(),
            "problem": self.problem,
            "identity": self.identity.as_ref().map(|(id, application)| json!({
                "object_id": id,
                "application": application,
            })),
            "expected": self.expected(),
            "category_ids": CATEGORIES,
            "subscriptions": subscriptions,
            "relations": {
                "found": relations,
                "rows_read": self.rows_read,
                "rows_total": self.rows_total,
                "partial": self.relations_partial,
            },
            "rules": { "state": rule_state, "resources_checked": rules_checked },
        })
    }

    fn detail(&self, id: &str, reading: Option<u32>, after: usize) -> Option<Value> {
        let sub = &self.subscriptions[*self.index.get(&id.to_ascii_lowercase())?];
        // A reader of an earlier reading starts at the first resource again.
        let after = if reading == Some(sub.reading) { after.min(sub.items.len()) } else { 0 };
        let items: Vec<Value> = sub
            .items
            .iter()
            .skip(after)
            .take(MAX_RESOURCES_PER_ANSWER)
            .map(|item| json!([
                item.group,
                category_of(&item.neutral_type),
                item.neutral_type,
                item.name,
                item.location,
            ]))
            .collect();
        let groups: Vec<Value> = sub
            .groups
            .iter()
            .map(|g| json!({ "name": g.name, "found": g.found, "expected": g.expected }))
            .collect();
        Some(json!({
            "id": sub.id,
            "run": self.started_ms,
            "reading": sub.reading,
            "after": after,
            "listed": sub.items.len(),
            "found": sub.found,
            "groups": groups,
            "items": items,
            "links": sub.links,
        }))
    }
}

impl DiscoveryProgress {
    fn lock(&self) -> MutexGuard<'_, Tracking> {
        self.tracking.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `change` on the tracked discovery, if there is one that is not finished.
    fn update(&self, change: impl FnOnce(&mut Run, i64)) {
        if let Tracking::Run(run) = &mut *self.lock() {
            change(run, current_unix_ms());
        }
    }

    pub(super) fn is_undecided(&self) -> bool {
        matches!(&*self.lock(), Tracking::Unknown)
    }

    pub(super) fn begin(&self, first_discovery: bool) {
        let mut tracking = self.lock();
        if !matches!(&*tracking, Tracking::Unknown) {
            return;
        }
        *tracking = if first_discovery {
            let mut run = Run::new(current_unix_ms());
            if self.checks_rules.load(Ordering::SeqCst) {
                run.rule_check = RuleCheck::Waiting;
            }
            Tracking::Run(Box::new(run))
        } else {
            Tracking::NotNeeded
        };
    }

    /// The subscriptions are not known yet, or none of them could be read.
    fn needs_preparation(&self) -> bool {
        matches!(&*self.lock(), Tracking::Run(run) if run.stage == Stage::Checking
            || (run.stage == Stage::Resources && run.problem.is_some()))
    }

    pub(super) fn lane_failed(&self, lane: SyncLane, failure: ObserverFailure) {
        self.update(|run, _| {
            let waits_for = match run.stage {
                Stage::Checking | Stage::Resources => SyncLane::ArmFast,
                Stage::Relations => SyncLane::ArgDeep,
                Stage::Rules | Stage::Done => return,
            };
            // A failed listing also stops the deep scan that follows it.
            if lane == waits_for || waits_for == SyncLane::ArmFast {
                run.saving = false;
                run.problem = Some(failure.code());
            }
        });
    }

    pub(super) fn subscription_started(&self, id: &str) {
        self.update(|run, now_ms| {
            if let Some(sub) = run.open_subscription(id) {
                sub.start_over();
                if sub.status == ScanStatus::Waiting {
                    sub.status = ScanStatus::Scanning;
                    sub.started_ms = Some(now_ms);
                }
            }
        });
    }

    pub(super) fn groups_found(&self, id: &str, rows: &[Value]) {
        self.update(|run, _| {
            if let Some(sub) = run.open_subscription(id) {
                for name in rows.iter().map(|row| text(row, "name")).filter(|n| !n.is_empty()) {
                    let index = sub.group(name);
                    // Azure's own spelling wins over the lower case one of a resource ID.
                    sub.groups[index].name = name.to_string();
                }
            }
        });
    }

    pub(super) fn resources_found(&self, id: &str, rows: &[Value]) {
        self.update(|run, _| {
            let Some(sub) = run.open_subscription(id) else { return };
            for row in rows {
                let group = extract_resource_group_from_arm_id(text(row, "id"));
                let neutral_type = resolve_neutral_resource_type(text(row, "type"), text(row, "kind"));
                sub.found += 1;
                sub.categories[category_of(&neutral_type)] += 1;
                let group = sub.group(if group.is_empty() { "-" } else { &group });
                sub.groups[group].found += 1;
                if sub.items.len() < MAX_NAMED_RESOURCES {
                    sub.items.push(Item {
                        name: text(row, "name").to_string(),
                        neutral_type,
                        location: text(row, "location").to_string(),
                        group,
                    });
                }
            }
        });
    }

    pub(super) fn subscription_ended(&self, id: &str, failure: Option<ObserverFailure>) {
        self.update(|run, now_ms| {
            let Some(sub) = run.open_subscription(id) else { return };
            sub.finished_ms = Some(now_ms);
            let Some(failure) = failure else {
                sub.status = ScanStatus::Done;
                sub.reason = None;
                // The listing is the answer. Resource Graph counted slightly different rows.
                sub.expected = Some(sub.found);
                for group in &mut sub.groups {
                    group.expected = Some(group.found);
                }
                return;
            };
            sub.start_over();
            sub.status = if matches!(
                failure.kind,
                FailureKind::Forbidden | FailureKind::SubscriptionDenied
            ) {
                ScanStatus::Denied
            } else {
                ScanStatus::Failed
            };
            sub.reason = Some(failure.code());
        });
    }

    pub(super) fn resources_listed(&self) {
        self.update(|run, _| run.saving = run.stage == Stage::Resources);
    }

    pub(super) fn relation_step(&self, step: RelationStep) {
        self.update(|run, _| {
            if run.stage == Stage::Relations {
                run.relation_step = Some(step);
                if step == RelationStep::Groups {
                    (run.rows_read, run.rows_total, run.problem) = (0, None, None);
                    run.relations_partial = false;
                }
            }
        });
    }

    pub(super) fn relation_rows_read(&self, rows: usize, total: Option<usize>) {
        self.update(|run, _| {
            if run.stage == Stage::Relations {
                run.rows_read += rows;
                run.rows_total = total.or(run.rows_total);
            }
        });
    }

    /// The relations of the deep scan, counted at the resource they start from.
    pub(super) fn relations_found<'a>(&self, links: impl Iterator<Item = &'a ProjectedLink>) {
        self.update(|run, _| {
            // A later scan also counts for a subscription that became readable since.
            if matches!(run.stage, Stage::Checking | Stage::Resources) {
                return;
            }
            for sub in &mut run.subscriptions {
                sub.links.clear();
            }
            for link in links {
                let scope = link.from_id.split('/').next().unwrap_or("");
                if let Some(index) = run.scopes.get(scope) {
                    let counts = &mut run.subscriptions[*index].links;
                    *counts.entry(link.link_type.clone()).or_default() += 1;
                }
            }
        });
    }

    /// Resource Graph did not answer, so this scan stores resources without most relations.
    pub(super) fn relations_unavailable(&self) {
        self.update(|run, _| run.relations_partial = run.stage == Stage::Relations);
    }

    /// A lane stored its result.
    pub(super) fn lane_finished(&self, lane: SyncLane) {
        self.update(|run, now_ms| match (lane, run.stage) {
            (SyncLane::ArmFast, Stage::Checking | Stage::Resources) => {
                (run.saving, run.problem) = (false, None);
                run.enter(Stage::Relations, now_ms);
            }
            (SyncLane::ArgDeep, Stage::Relations) => {
                run.problem = None;
                let next = if run.rule_check == RuleCheck::Off { Stage::Done } else { Stage::Rules };
                run.enter(next, now_ms);
            }
            _ => {}
        });
    }

    /// Tells the discovery that this process checks rules after a change.
    pub fn expect_rule_check(&self) {
        self.checks_rules.store(true, Ordering::SeqCst);
        self.update(|run, _| {
            if run.rule_check == RuleCheck::Off && run.stage != Stage::Done {
                run.rule_check = RuleCheck::Waiting;
            }
        });
    }

    /// Whether the relations are known and no rule check has started since. The first discovery
    /// asks for a check itself, so that it does not wait for the next scheduled one.
    #[must_use]
    pub fn rule_check_due(&self) -> bool {
        matches!(&*self.lock(), Tracking::Run(run)
            if run.stage == Stage::Rules && run.rule_check == RuleCheck::Waiting)
    }

    /// Whether the check that starts now covers the discovered relations.
    #[must_use]
    pub fn rule_check_started(&self) -> bool {
        let mut covers = false;
        self.update(|run, _| {
            covers = run.stage == Stage::Rules;
            if covers {
                run.rule_check = RuleCheck::Running;
            }
        });
        covers
    }

    /// `checked` is the number of resources, or `None` when the check failed.
    pub fn rule_check_ended(&self, checked: Option<usize>) {
        self.update(|run, now_ms| {
            run.rule_check = checked.map_or(RuleCheck::Failed, RuleCheck::Done);
            if run.stage == Stage::Rules {
                run.enter(Stage::Done, now_ms);
            }
        });
    }

    /// The whole state for the Console: `{"state":"none"}` when there is nothing to show, and
    /// `{"state":"unknown"}` until the observer has looked whether this is the first discovery.
    #[must_use]
    pub fn board(&self) -> Value {
        let now_ms = current_unix_ms();
        let mut tracking = self.lock();
        if let Tracking::Run(run) = &mut *tracking {
            run.finish_overdue_rule_check(now_ms);
            if run.finished_ms.is_none_or(|at| now_ms - at < KEEP_FINISHED_MS) {
                return run.board(now_ms);
            }
            *tracking = Tracking::NotNeeded;
        }
        let state = if matches!(*tracking, Tracking::Unknown) { "unknown" } else { "none" };
        json!({ "state": state })
    }

    fn detail(&self, id: &str, reading: Option<u32>, after: usize) -> Option<Value> {
        match &*self.lock() {
            Tracking::Run(run) => run.detail(id, reading, after),
            _ => None,
        }
    }

    fn identity_known(&self, token: &str) {
        let Some(object_id) = extract_jwt_claim_str(token, "oid") else { return };
        let application = extract_jwt_claim_str(token, "idtyp").as_deref() == Some("app");
        self.update(|run, _| run.identity = Some((object_id, application)));
    }

    /// `counted` has the resources of each resource group, or is `None` when Azure gave no count.
    fn prepared(
        &self,
        scanned: &[String],
        readable: &[Value],
        pending: &[Value],
        counted: Option<&[Value]>,
        allowed_groups: &BTreeMap<String, Vec<String>>,
    ) {
        let names: HashMap<String, &str> = readable
            .iter()
            .map(|row| (text(row, "subscriptionId").to_ascii_lowercase(), text(row, "name")))
            // The proxy projection repeats the ID when Azure gave no name.
            .filter(|(id, name)| !name.is_empty() && !name.eq_ignore_ascii_case(id))
            .collect();
        self.update(|run, now_ms| {
            for id in scanned {
                let name = names.get(&id.to_ascii_lowercase()).map(|name| (*name).to_string());
                run.add(id, name, ScanStatus::Waiting);
                if let Some(sub) = run.open_subscription(id) {
                    sub.expected = counted.map(|_| 0);
                }
            }
            for row in counted.unwrap_or_default() {
                let id = text(row, "subscriptionId").to_ascii_lowercase();
                let group = text(row, "resourceGroup");
                let outside = allowed_groups
                    .get(&id)
                    .is_some_and(|names| !names.iter().any(|name| name.eq_ignore_ascii_case(group)));
                let count = row["found"].as_u64().and_then(|n| usize::try_from(n).ok());
                if let (false, Some(count), Some(sub)) = (outside, count, run.open_subscription(&id)) {
                    let index = sub.group(if group.is_empty() { "-" } else { group });
                    sub.groups[index].expected = Some(count);
                    sub.expected = Some(sub.expected.unwrap_or(0) + count);
                }
            }
            for row in pending {
                let id = text(row, "subscriptionId");
                let name = Some(text(row, "name")).filter(|name| *name != id);
                run.add(id, name.map(String::from), ScanStatus::Denied);
            }
            run.problem = None;
            run.enter(Stage::Resources, now_ms);
        });
    }
}

impl AzureInventoryObserverState {
    #[must_use]
    pub fn discovery_progress(&self) -> DiscoveryProgress {
        self.discovery.clone()
    }

    /// Tracks this discovery unless the database holds a finished deep scan.
    pub(super) async fn decide_first_discovery(&self) {
        if !self.discovery.is_undecided() {
            return;
        }
        let Some(config) =
            self.config.database_url.as_deref().and_then(|dsn| PgConnectionConfig::from_dsn(dsn).ok())
        else {
            return;
        };
        let sql = format!(
            "SELECT 1 FROM state_kv WHERE key = {} AND (value->'lanes'->>'arg_deep' IS NOT NULL \
             OR (value->>'cycle_seq')::bigint >= {SETTLED_AFTER_CYCLES})",
            pg_quote_literal(OBSERVER_STATUS_KV_KEY)
        );
        // Without an answer the next cycle asks again.
        if let Ok(answer) = PgWireClient::query_once(&config, &sql).await {
            self.discovery.begin(answer.rows.is_empty());
        }
    }

    /// Reads the names and sizes of the subscriptions before the first listing. Both are for
    /// display, so a failure or a slow answer leaves them out and never stops the listing.
    pub(super) async fn prepare_discovery(
        &self,
        arm_base: &str,
        token: &str,
        subscriptions: &[String],
        allowed_groups: &BTreeMap<String, Vec<String>>,
    ) {
        if !self.discovery.needs_preparation() {
            return;
        }
        let list_url = format!("{arm_base}/subscriptions?api-version=2022-12-01");
        let (named, counted) = tokio::join!(
            tokio::time::timeout(
                PREPARE_LIMIT,
                list_arm_paginated(&list_url, token, self.config.allow_loopback_test),
            ),
            tokio::time::timeout(
                PREPARE_LIMIT,
                query_arg_paginated(arm_base, token, subscriptions, COUNT_KQL),
            ),
        );
        let readable: Vec<Value> = named
            .ok()
            .and_then(Result::ok)
            .map(|page| page.rows.iter().filter_map(normalize_arm_subscription_for_proxy).collect())
            .unwrap_or_default();
        let counted = counted.ok().and_then(Result::ok).filter(|page| page.complete);
        let pending = pending_subscriptions(
            std::env::var("FDAI_PENDING_SUBSCRIPTIONS_B64").ok().as_deref(),
            &readable,
        );
        self.discovery.identity_known(token);
        self.discovery.prepared(
            subscriptions,
            &readable,
            &pending,
            counted.as_ref().map(|page| page.rows.as_slice()),
            allowed_groups,
        );
    }
}

pub(super) async fn handle_discovery(
    State(state): State<AzureInventoryObserverState>,
) -> impl IntoResponse {
    fdai_http_runtime::json_no_store(StatusCode::OK, state.discovery.board())
}

#[derive(Deserialize)]
pub(super) struct DetailQuery {
    id: String,
    reading: Option<u32>,
    #[serde(default)]
    after: usize,
}

pub(super) async fn handle_discovery_subscription(
    State(state): State<AzureInventoryObserverState>,
    Query(query): Query<DetailQuery>,
) -> impl IntoResponse {
    match state.discovery.detail(&query.id, query.reading, query.after) {
        Some(detail) => fdai_http_runtime::json_no_store(StatusCode::OK, detail),
        None => fdai_http_runtime::json_no_store(
            StatusCode::NOT_FOUND,
            json!({ "error": "discovery_subscription_unknown" }),
        ),
    }
}

#[cfg(test)]
#[path = "discovery_progress_tests.rs"]
mod tests;
