// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads `fdai.breach-investigation.v1` and turns its cases into the facts of a report.
//!
//! The format carries verdicts, reasons, access, remediation and coverage. It does not carry what only
//! people or a policy decide: priority, a title, the owner, the due date and the rollback. Those come in
//! as an [`Overlay`] for each case, so a missing value is visible instead of being invented here.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::{
    Activity, Author, Coverage, Finding, FindingState, Locale, Priority, ReportBundle, Statement,
    StatementKind, Unix, Verdict,
};
use crate::StudioError;

pub const SCHEMA: &str = "fdai.breach-investigation.v1";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub schema: String,
    pub generated_at_ms: i64,
    pub looked_back_to_ms: i64,
    pub incomplete: bool,
    pub cases: Vec<Case>,
    pub coverage: Vec<SourceState>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Actor {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reason {
    pub code: String,
    pub certainty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pointer {
    pub source: String,
    pub operation: String,
    pub outcome: String,
    pub first_ms: i64,
    pub last_ms: i64,
    pub count: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Way {
    pub role: String,
    pub scope: String,
    #[serde(default)]
    pub through_group: bool,
    #[serde(default)]
    pub inherited: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub granted_at_ms: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Access {
    pub state: String,
    pub checked_at_ms: i64,
    pub ways: Vec<Way>,
    #[serde(default)]
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Correction {
    pub at_ms: i64,
    pub field: String,
    pub from: String,
    pub to: String,
    pub was_wrong: bool,
    #[serde(default)]
    pub because: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Case {
    pub id: String,
    pub topic: String,
    pub verdict: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_reason: Option<String>,
    pub subscription_id: String,
    pub resource_id: String,
    pub actor: Actor,
    #[serde(default)]
    pub source_ips: Vec<String>,
    pub first_ms: i64,
    pub last_ms: i64,
    pub succeeded: u32,
    pub refused: u32,
    pub reasons: Vec<Reason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why_allowed: Option<Access>,
    #[serde(default)]
    pub unknowns: Vec<String>,
    pub evidence: Vec<Pointer>,
    #[serde(default)]
    pub history: Vec<Correction>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceState {
    pub source: String,
    pub state: String,
}

/// What the format does not carry.
#[derive(Clone, Debug)]
pub struct Overlay {
    pub finding: String,
    pub priority: Priority,
    pub title: String,
    pub plain: String,
    pub state: FindingState,
    pub actions: Vec<String>,
}

/// The sentence of a code, or `None` for a code that this version does not know.
pub type Sentence<'a> = &'a dyn Fn(&str, &BTreeMap<String, String>, Locale) -> Option<String>;

fn verdict(code: &str) -> Option<Verdict> {
    Some(match code {
        "confirmed_breach" => Verdict::Confirmed,
        "suspected" => Verdict::Suspected,
        "attempt" => Verdict::Attempt,
        "needs_review" => Verdict::NeedsReview,
        "presumed_normal" => Verdict::Normal,
        _ => return None,
    })
}

#[must_use]
pub fn coverage(state: &str) -> Coverage {
    match state {
        "observed" => Coverage::Complete,
        "partial" => Coverage::Partial,
        // `not_connected`, `unknown` and anything newer: never read as "seen".
        _ => Coverage::Missing,
    }
}

/// Last part of an Azure resource ID, which is the name that people know.
#[must_use]
pub fn resource_name(id: &str) -> &str {
    id.rsplit('/').find(|p| !p.is_empty()).unwrap_or(id)
}

fn seconds(ms: i64) -> Unix {
    ms.div_euclid(1000)
}

/// Adds the evidence rows of all cases. Call it before the rows get their IDs.
///
/// `source_id` gives the ID of a collected source for its code. The returned key of a row is
/// `case id#number of the pointer`.
pub fn rows(
    r: &Report,
    b: &ReportBundle,
    overlays: &BTreeMap<String, Overlay>,
    source_id: &dyn Fn(&str) -> String,
) -> Result<Vec<(String, Activity)>, StudioError> {
    if r.schema != SCHEMA {
        return Err(StudioError::Facts(vec![format!("unknown investigation format {}", r.schema)]));
    }
    let mut out = Vec::new();
    for c in &r.cases {
        let sub = b
            .subscriptions
            .iter()
            .find(|s| s.azure_id == c.subscription_id)
            .ok_or_else(|| {
                StudioError::Facts(vec![format!("case {} is in a subscription outside the scope", c.id)])
            })?;
        let who = b
            .principals
            .iter()
            .find(|p| p.name == c.actor.name || p.name == c.actor.id)
            .map_or_else(|| c.actor.name.clone(), |p| p.id.clone());
        for (i, e) in c.evidence.iter().enumerate() {
            out.push((
                format!("{}#{i}", c.id),
                Activity {
                    id: String::new(),
                    at: seconds(e.first_ms),
                    last: seconds(e.last_ms),
                    count: e.count,
                    tenant: sub.tenant.clone(),
                    subscription: sub.id.clone(),
                    principal: who.clone(),
                    operation: e.operation.clone(),
                    target: resource_name(&c.resource_id).to_string(),
                    result: e.outcome.clone(),
                    source_ip: c.source_ips.first().cloned().unwrap_or_else(|| "-".into()),
                    source: source_id(&e.source),
                    findings: overlays.get(&c.id).map(|o| o.finding.clone()).into_iter().collect(),
                },
            ));
        }
    }
    Ok(out)
}

/// Turns the cases that have an overlay into findings. `ids` maps the keys of [`rows`] to row IDs.
///
/// Returns the findings and the codes without a sentence, which the caller has to report.
pub fn findings(
    r: &Report,
    b: &ReportBundle,
    overlays: &BTreeMap<String, Overlay>,
    ids: &BTreeMap<String, String>,
    access_source: &str,
    sentence: Sentence<'_>,
) -> (Vec<Finding>, Vec<String>) {
    let l = b.meta.locale;
    let ko = l == Locale::Ko;
    let mut out = Vec::new();
    let mut unknown_codes = Vec::new();
    for c in &r.cases {
        let (Some(o), Some(v)) = (overlays.get(&c.id), verdict(&c.verdict)) else {
            continue;
        };
        let all: Vec<String> = (0..c.evidence.len())
            .filter_map(|i| ids.get(&format!("{}#{i}", c.id)).cloned())
            .collect();
        // The rows whose time holds the statement; all rows of the case when none does.
        let cite = |at: Option<i64>| -> Vec<String> {
            let near: Vec<String> = c
                .evidence
                .iter()
                .enumerate()
                .filter(|(_, e)| at.is_some_and(|t| (e.first_ms..=e.last_ms).contains(&t)))
                .filter_map(|(i, _)| ids.get(&format!("{}#{i}", c.id)).cloned())
                .collect();
            if near.is_empty() { all.clone() } else { near }
        };
        let mut say = |code: &str, values: &BTreeMap<String, String>| {
            let s = sentence(code, values, l);
            if s.is_none() {
                unknown_codes.push(code.to_string());
            }
            s
        };
        let mut statements = Vec::new();
        let mut push = |kind, text, evidence| {
            statements.push(Statement { kind, text, evidence, author: Author::Rule });
        };
        for reason in &c.reasons {
            let Some(text) = say(&reason.code, &reason.values) else { continue };
            let kind = match (v, reason.certainty.as_str()) {
                (Verdict::Normal, _) => StatementKind::NormalBasis,
                (_, "fact") => StatementKind::Fact,
                _ => StatementKind::Inference,
            };
            push(kind, text, cite(reason.at_ms));
        }
        if let Some(w) = &c.why_allowed {
            let source = vec![access_source.to_string()];
            for way in &w.ways {
                let from = way.granted_at_ms.map(|t| b.meta.local(seconds(t)).date());
                let scope = resource_name(&way.scope);
                let scope = b.subscriptions.iter().find(|s| s.azure_id == scope).map_or(scope, |s| &s.name);
                let mut t = if ko {
                    format!("{scope} 범위에 {} 역할이 있어 Azure가 허용했습니다.", way.role)
                } else {
                    format!("Azure allowed it because of the role {} on {scope}.", way.role)
                };
                if way.inherited {
                    t.push_str(l.t(
                        " The role covers more than this resource.",
                        " 이 리소스보다 넓은 범위에 준 역할입니다.",
                    ));
                }
                if way.through_group {
                    t.push_str(l.t(" It comes from a group.", " 그룹을 통해 받은 역할입니다."));
                }
                if let Some(d) = from {
                    t.push_str(&if ko { format!(" {d}에 준 역할입니다.") } else { format!(" It was given on {d}.") });
                }
                push(StatementKind::WhyAllowed, t, source.clone());
            }
            for note in &w.notes {
                if let Some(text) = say(note, &BTreeMap::new()) {
                    push(StatementKind::WhyAllowed, text, source.clone());
                }
            }
            if w.state != "explained" {
                push(
                    StatementKind::WhyAllowed,
                    l.t("The known roles do not explain why Azure allowed it.", "알려진 역할로는 허용된 이유를 설명할 수 없습니다.").into(),
                    source,
                );
            }
        }
        for h in c.history.iter().filter(|h| h.field == "verdict") {
            let (Some(from), Some(to)) = (verdict(&h.from), verdict(&h.to)) else { continue };
            let mut t = if ko {
                format!("이전 판정은 '{}'이었고 지금 판정은 '{}'입니다.", from.label(l), to.label(l))
            } else {
                format!("The verdict changed from '{}' to '{}'.", from.label(l), to.label(l))
            };
            if h.was_wrong {
                t.push_str(l.t(" The earlier verdict has been corrected.", " 이전 판정을 정정했습니다."));
            }
            push(StatementKind::Correction, t, all.clone());
            for code in &h.because {
                if let Some(x) = c.reasons.iter().find(|r| &r.code == code) {
                    if let Some(text) = say(&x.code, &x.values) {
                        push(StatementKind::Correction, text, cite(x.at_ms));
                    }
                }
            }
        }
        for code in &c.unknowns {
            if let Some(text) = say(code, &BTreeMap::new()) {
                push(StatementKind::Limit, text, all.clone());
            }
        }
        out.push(Finding {
            id: o.finding.clone(),
            priority: o.priority,
            verdict: v,
            state: o.state,
            title: o.title.clone(),
            plain: o.plain.clone(),
            tenant: b
                .subscriptions
                .iter()
                .find(|s| s.azure_id == c.subscription_id)
                .map(|s| s.tenant.clone())
                .unwrap_or_default(),
            first_seen: seconds(c.first_ms),
            last_seen: seconds(c.last_ms),
            statements,
            actions: o.actions.clone(),
        });
    }
    (out, unknown_codes)
}
