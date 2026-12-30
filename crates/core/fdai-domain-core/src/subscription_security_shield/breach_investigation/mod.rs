// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Follows what happened to exposed secrets, temporary access, and rights over days, and judges it.
//!
//! The mandatory controls judge one act at the moment it happens. An investigation needs the rest of
//! the story: was the key that someone read replaced, was the disk link taken back, does the role that
//! a suspected account gave away still exist, and was that access normal work in the first place.
//!
//! [`facts`] reduces records to the few values a judgement needs, [`judge`] turns all facts into cases,
//! [`access`] explains why Azure allowed an act, and [`coverage`] says which questions the connected
//! records can answer. The raw records stay in Azure. Judging is a pure function of the facts, so
//! records that arrive late, or a longer look back, correct an earlier verdict; the correction is kept.
//!
//! [`InvestigationReport`] is the contract that reports and screens read. Every reason is a code with
//! values; [`labels`] holds the sentence for each code in Korean and English.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub mod access;
pub mod coverage;
pub mod facts;
pub mod judge;
pub mod labels;
pub mod operations;
pub mod present;
#[cfg(test)]
mod tests;

pub use access::{explain_access, RoleGrant};
pub use coverage::{source_coverage, CoverageInput, CoverageState, SourceCoverage};
pub use facts::{Actor, ActorKind, Fact, FactStore, Outcome};
pub use judge::{judge, FollowUp, JudgeContext};
pub use labels::Label;
pub use operations::{classify_operation, Act};
pub use present::describe;

/// Version of [`InvestigationReport`]. A field may be added without a new version; it never changes
/// its meaning.
pub const INVESTIGATION_SCHEMA: &str = "fdai.breach-investigation.v1";

/// What the evidence says about a case, gravest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Done with success by an identity that is proven to be compromised.
    ConfirmedBreach,
    /// Success, and the circumstances point to an attack, but nothing proves it.
    Suspected,
    /// Azure refused it.
    Attempt,
    /// Success without a sign of an attack or of normal work. A person has to look.
    NeedsReview,
    /// Someone acted against an earlier case.
    Response,
    /// Looks like normal work; `normal_reason` says which kind. Always an estimate.
    PresumedNormal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NormalReason {
    Automation,
    Backup,
    Service,
    User,
}

/// `Fact`: the records state it. `Estimate`: FDAI concluded it, and it has to be shown as such.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Certainty {
    Fact,
    Estimate,
}

/// What a case is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// A key, token, or other secret was asked for.
    SecretExposure,
    /// A link to a disk, snapshot, or restore point was issued.
    TemporaryAccess,
    /// A role was given away.
    RoleAssignment,
    /// An AI account was created.
    AiAccount,
    /// A command ran on a machine or in a cluster.
    RemoteCommand,
    /// A secret or trusted issuer was added to an application or managed identity.
    IdentityCredential,
    /// One identity read many secrets in a short time.
    BulkRead,
    /// A protection, a limit, or the subscription itself was changed.
    ControlChange,
    /// Someone acted against an earlier case.
    Countermeasure,
    /// A user with little history signed in from a network never seen for them.
    UnfamiliarSignIn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemediationState {
    Open,
    /// Some steps are proven, others are not.
    Partial,
    /// Every step is proven by a record.
    Done,
    /// No connected record can show it. Never the same as `Done` or as "no problem".
    Unknown,
    /// Nothing has to be done, for example after a refused request.
    NotNeeded,
}

/// One statement behind a verdict. `code` is stable; `values` are the few facts that it needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub code: String,
    pub certainty: Certainty,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
    /// IDs of the [`EvidencePointer`]s of the case that show it. Empty when it rests on a setting of
    /// FDAI and not on a record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
}

impl Reason {
    #[must_use]
    pub fn new(code: &str, certainty: Certainty) -> Self {
        Self { code: code.to_string(), certainty, at_ms: None, values: BTreeMap::new(), evidence: Vec::new() }
    }

    #[must_use]
    pub fn at(mut self, at_ms: i64) -> Self {
        self.at_ms = Some(at_ms);
        self
    }

    #[must_use]
    pub fn with(mut self, key: &str, value: impl ToString) -> Self {
        self.values.insert(key.to_string(), value.to_string());
        self
    }

    #[must_use]
    pub fn shown_by(mut self, facts: &[&Fact]) -> Self {
        self.evidence.extend(facts.iter().map(|f| f.evidence_id()));
        self.evidence.sort();
        self.evidence.dedup();
        self
    }
}

/// Points to the record in Azure that a case rests on. The record itself is not copied.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidencePointer {
    /// The same for the same identity, resource, operation, outcome, and source in every case and
    /// every report.
    #[serde(default)]
    pub id: String,
    /// Source code as in [`SourceCoverage::source`].
    pub source: String,
    pub operation: String,
    pub outcome: Outcome,
    /// Entra object ID, or the name when the record has no ID. Empty when nobody is named.
    #[serde(default)]
    pub actor_id: String,
    #[serde(default)]
    pub resource_id: String,
    /// At most ten.
    #[serde(default)]
    pub addresses: Vec<String>,
    pub first_ms: i64,
    pub last_ms: i64,
    pub count: u32,
}

/// One way in which Azure allows the act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessWay {
    pub role: String,
    pub assignment_id: String,
    pub scope: String,
    /// The role is held by a group that the identity belongs to.
    pub through_group: bool,
    /// The role was given at a wider scope than the resource.
    pub inherited: bool,
    /// The role was switched on for a limited time (Privileged Identity Management).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activated: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_changed_at_ms: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessState {
    /// At least one way is proven.
    Explained,
    /// No known role allows it. The notes say what could not be seen.
    Unknown,
}

/// Why Azure allowed an act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccessExplanation {
    pub state: AccessState,
    /// The roles are those known at this time, which can be later than the act.
    pub checked_at_ms: i64,
    pub ways: Vec<AccessWay>,
    /// Codes, for example `not_actions_do_not_deny` or `groups_not_known`.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemediationStep {
    pub code: String,
    pub state: RemediationState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub done_by: String,
    /// How it is known: `activity_record`, `expired`, `resource_read`, `resource_deleted`, or why not.
    pub basis: String,
    /// IDs of the records that prove it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    /// What people entered. It never changes `state`: only a record in Azure does.
    #[serde(default, skip_serializing_if = "StepNote::is_empty")]
    pub entered: StepNote,
    /// How to do it. Present in a report, not in the database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guide: Option<StepGuide>,
}

/// What people entered about a step. An empty field was not decided yet.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StepNote {
    pub owner: String,
    pub due_ms: Option<i64>,
    /// Somebody said that it is done. Compare with `done_at_ms`, which a record in Azure proves.
    pub reported_done_at_ms: Option<i64>,
    pub reported_by: String,
}

impl StepNote {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// FDAI only proposes the command; it never runs it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepGuide {
    /// Azure CLI. Empty when there is no single command for this resource.
    pub command: String,
    pub impact: Label,
    pub undo: Label,
    /// How FDAI, or a person, sees that it is done.
    pub verify: Label,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remediation {
    pub state: RemediationState,
    pub steps: Vec<RemediationStep>,
}

/// How soon people have to act. `P1`: now. `P2`: today. `P3`: this week. `P4`: for information.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Priority {
    P1,
    P2,
    P3,
    #[default]
    P4,
}

/// How a case stood in the last report that people received.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reported {
    pub at_ms: i64,
    pub verdict: Verdict,
    pub priority: Priority,
}

/// An earlier statement of the same case and what replaced it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Correction {
    pub at_ms: i64,
    /// `verdict` or `remediation`.
    pub field: String,
    pub from: String,
    pub to: String,
    /// The earlier statement was wrong, not only outdated by a new act.
    pub was_wrong: bool,
    /// Codes that are among the reasons now and were not before.
    pub because: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Case {
    /// Stays the same as long as the case is about the same identity and resource.
    pub id: String,
    pub topic: Topic,
    pub verdict: Verdict,
    pub certainty: Certainty,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_reason: Option<NormalReason>,
    pub subscription_id: String,
    pub resource_id: String,
    pub actor: Actor,
    pub source_ips: Vec<String>,
    pub first_ms: i64,
    pub last_ms: i64,
    pub succeeded: u32,
    pub refused: u32,
    pub reasons: Vec<Reason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_allowed: Option<AccessExplanation>,
    pub remediation: Remediation,
    /// Codes of what the connected records cannot show about this case.
    pub unknowns: Vec<String>,
    pub evidence: Vec<EvidencePointer>,
    #[serde(default)]
    pub history: Vec<Correction>,
    #[serde(default)]
    pub priority: Priority,
    /// Codes of why it has this priority.
    #[serde(default)]
    pub priority_because: Vec<String>,
    /// Cases that belong to one event share it. Empty for normal work.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub incident_id: String,
    /// One line, and one plain sentence. Present in a report, not in the database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Label>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Label>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_report: Option<Reported>,
}

/// Cases that belong together because the same suspect, or what a suspect prepared, is behind them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Incident {
    pub id: String,
    /// The most urgent of its cases.
    pub priority: Priority,
    pub verdict: Verdict,
    pub first_ms: i64,
    pub last_ms: i64,
    pub case_ids: Vec<String>,
    pub links: Vec<Link>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkState {
    /// A record shows that it was used.
    Used,
    /// It is open, and no record shows a use.
    Reachable,
    /// Azure refused it, or it was closed since.
    Blocked,
    /// No connected record can tell. Never the same as `Blocked`.
    Unknown,
}

/// One way from an identity or an address to a resource or another identity.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Link {
    /// `identity:<ID>`, `address:<address>`, or `resource:<resource ID>`.
    pub from: String,
    pub to: String,
    /// `management`, `key`, `disk_link`, `role`, or `credential`.
    pub via: String,
    pub state: LinkState,
    pub case_id: String,
}

/// What an identity of a grave case can still do now.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountState {
    pub id: String,
    pub name: String,
    pub kind: ActorKind,
    /// `None`: not known, and `not_known_because` says why.
    pub enabled: Option<bool>,
    /// Tokens issued before this time no longer work. A new account has a time too, so only one after
    /// the first act of the case is an answer to it.
    pub sessions_revoked_at_ms: Option<i64>,
    /// Role assignments that the identity still has, itself or through a group.
    pub roles_left: Option<u32>,
    pub checked_at_ms: Option<i64>,
    pub not_known_because: Vec<String>,
}

/// State of the keys of one resource whose keys were read. It never holds a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyState {
    pub resource_id: String,
    pub last_read_ms: i64,
    /// The request log of the resource is read. If not, an empty `last_used_ms` says nothing.
    pub use_is_visible: bool,
    /// Last successful request with a key. Azure does not record with which one.
    pub last_used_ms: Option<i64>,
    /// The replacement of each key since it was read last.
    pub keys: Vec<KeyReplacement>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyReplacement {
    /// `first_key_replaced`, `second_key_replaced`, or `secret_replaced`.
    pub code: String,
    pub state: RemediationState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_at_ms: Option<i64>,
}

/// One read of a source: what was asked, for which time, and whether the answer was whole.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Collection {
    /// Subscription, management group, `tenant`, or workspace. Empty: all that are monitored.
    pub scope: String,
    /// The KQL query or the path of the REST call. It never holds a secret.
    pub query: String,
    pub from_ms: i64,
    pub to_ms: i64,
    /// `None` for a source that is read again and again; its records are counted when a case is
    /// read again.
    pub rows: Option<u64>,
    /// Only `true` when every page was read.
    pub complete: bool,
    /// Why it is not complete, without names from the answer.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why_not: String,
}

pub const RECORDS_SCHEMA: &str = "fdai.breach-investigation-records.v1";

/// A record as Azure has it now. FDAI reads it for this answer and does not store it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivityRecord {
    /// The [`EvidencePointer`] that it belongs to.
    pub evidence_id: String,
    pub at_ms: i64,
    pub source: String,
    pub subscription_id: String,
    pub actor_id: String,
    pub actor_name: String,
    pub operation: String,
    pub resource_id: String,
    pub outcome: Outcome,
    pub address: String,
    /// More than one for a source that Azure answers only summed up.
    pub count: u32,
}

/// Number of records of one evidence on one day (UTC).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayCount {
    pub evidence_id: String,
    pub day_ms: i64,
    pub count: u32,
}

/// Answer to a request for the records of one case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRecords {
    pub schema: String,
    pub case_id: String,
    pub read_at_ms: i64,
    pub tenant_id: String,
    /// Newest first, and limited; `per_day` counts all that were read.
    pub records: Vec<ActivityRecord>,
    pub per_day: Vec<DayCount>,
    pub collections: Vec<Collection>,
    /// Every evidence of the case was read again, and nothing was cut.
    pub complete: bool,
    /// Evidence of a source that cannot be read again this way.
    pub not_read_again: Vec<String>,
}

/// Everything that a report or a screen reads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvestigationReport {
    pub schema: String,
    pub generated_at_ms: i64,
    /// Nothing before this time was looked at.
    pub looked_back_to_ms: i64,
    /// Records or cases were dropped because there were too many. Then the report is not complete.
    pub incomplete: bool,
    /// Gravest verdict first, newest first within it.
    pub cases: Vec<Case>,
    pub coverage: Vec<SourceCoverage>,
    /// Korean and English sentence for every code in this report.
    #[serde(default)]
    pub labels: BTreeMap<String, Label>,
    /// Most urgent first.
    #[serde(default)]
    pub incidents: Vec<Incident>,
    #[serde(default)]
    pub accounts: Vec<AccountState>,
    #[serde(default)]
    pub keys: Vec<KeyState>,
    #[serde(default)]
    pub tenant_id: String,
    /// `subscription ID -> name`. One without a name could not be read.
    #[serde(default)]
    pub subscriptions: BTreeMap<String, String>,
}

impl InvestigationReport {
    #[must_use]
    pub fn new(generated_at_ms: i64, looked_back_to_ms: i64, incomplete: bool, mut cases: Vec<Case>, coverage: Vec<SourceCoverage>) -> Self {
        cases.iter_mut().for_each(describe);
        let incidents = present::incidents_of(&cases);
        let mut report = Self {
            schema: INVESTIGATION_SCHEMA.to_string(), generated_at_ms, looked_back_to_ms, incomplete, cases, coverage, labels: BTreeMap::new(),
            incidents, accounts: Vec::new(), keys: Vec::new(), tenant_id: String::new(), subscriptions: BTreeMap::new(),
        };
        report.labels = labels::labels_for(&report);
        report
    }

    /// Adds the state of accounts and keys, with the sentences for their codes.
    #[must_use]
    pub fn with_states(mut self, accounts: Vec<AccountState>, keys: Vec<KeyState>) -> Self {
        (self.accounts, self.keys) = (accounts, keys);
        self.labels = labels::labels_for(&self);
        self
    }

    /// Only when every source is connected may an empty list of cases be read as "nothing found".
    #[must_use]
    pub fn may_say_nothing_found(&self) -> bool {
        self.cases.is_empty() && !self.incomplete && self.coverage.iter().all(|s| s.state == CoverageState::Observed)
    }
}
