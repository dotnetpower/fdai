// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Checks the facts before a file is made, and removes model sentences that no record supports.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::figures::{change_of, is_open, Change};
use crate::model::{ActionState, Author, Priority, ReportBundle, Statement, StatementKind, Verdict};
use crate::StudioError;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// Model sentences that were left out, with the finding and the reason.
    pub dropped: Vec<(String, String)>,
}

/// Text of every record a sentence can cite, by ID.
fn records(b: &ReportBundle) -> HashMap<String, String> {
    let mut m = HashMap::with_capacity(b.activities.len() + 64);
    for a in &b.activities {
        let at = b.meta.local(a.at);
        m.insert(
            a.id.clone(),
            [
                a.id.as_str(), &at.minute(), &a.count.to_string(), &a.operation, &a.target, &a.result, &a.source_ip,
                b.principal_name(&a.principal), b.subscription_name(&a.subscription),
                b.tenant_name(&a.tenant),
            ]
            .join(" "),
        );
    }
    for s in &b.sources {
        m.insert(s.id.clone(), format!("{} {} {} {} {}", s.id, s.name, s.scope, s.rows.map(|n| n.to_string()).unwrap_or_default(), s.gap));
    }
    for p in &b.principals {
        m.insert(p.id.clone(), format!("{} {} {} {} {}", p.id, p.name, p.kind, p.roles, p.state));
    }
    for k in &b.ai_keys {
        let day = |v: Option<i64>| v.map(|v| b.meta.local(v).minute()).unwrap_or_default();
        m.insert(
            k.id.clone(),
            format!("{} {} {} {} {}", k.id, k.resource, k.found_in, day(k.last_used), day(k.rotated_at)),
        );
    }
    for s in &b.subscriptions {
        m.insert(s.id.clone(), format!("{} {} {} {}", s.id, s.name, s.purpose, s.resources.map(|n| n.to_string()).unwrap_or_default()));
    }
    m
}

fn numbers(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|t| !t.is_empty())
        .map(|t| t.trim_start_matches('0').to_string())
        .collect()
}

/// Why a model sentence may not appear, or `None` when its records support it.
///
/// This is a mechanical floor, not a proof of meaning: every cited record exists, every number of the
/// sentence is in those records or counts them, and every known name in it belongs to a cited record.
fn unsupported(s: &Statement, records: &HashMap<String, String>, names: &BTreeSet<&str>) -> Option<String> {
    if s.evidence.is_empty() {
        return Some("no evidence ID".into());
    }
    let mut cited = String::new();
    for id in &s.evidence {
        match records.get(id) {
            Some(t) => {
                cited.push_str(t);
                cited.push('\n');
            }
            None => return Some(format!("evidence {id} does not exist")),
        }
    }
    let mut allowed = numbers(&cited);
    allowed.insert(s.evidence.len().to_string());
    if let Some(n) = numbers(&s.text).difference(&allowed).next() {
        return Some(format!("number {n} is not in the evidence"));
    }
    names
        .iter()
        .find(|n| s.text.contains(**n) && !cited.contains(**n))
        .map(|n| format!("name {n} is not in the evidence"))
}

/// Removes unsupported model sentences and refuses facts that contradict each other.
///
/// # Errors
/// Returns every contradiction found, so that they can be fixed together.
pub fn validate(b: &mut ReportBundle) -> Result<Checked, StudioError> {
    let records = records(b);
    let mut out = Checked::default();
    {
        let names: BTreeSet<String> = b
            .principals
            .iter()
            .map(|p| p.name.clone())
            .chain(b.subscriptions.iter().map(|s| s.name.clone()))
            .chain(b.activities.iter().map(|a| a.target.clone()))
            .filter(|n| n.chars().count() >= 3)
            .collect();
        let names: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        for f in &mut b.findings {
            f.statements.retain(|s| {
                if s.author != Author::Ai {
                    return true;
                }
                match unsupported(s, &records, &names) {
                    None => true,
                    Some(why) => {
                        out.dropped.push((f.id.clone(), why));
                        false
                    }
                }
            });
        }
    }

    let mut errors = Vec::new();
    if b.meta.period_from >= b.meta.period_to {
        errors.push("the period ends before it starts".to_string());
    }
    let mut seen = BTreeMap::<&str, u32>::new();
    let ids = b.findings.iter().map(|f| &f.id)
        .chain(b.actions.iter().map(|a| &a.id))
        .chain(b.incidents.iter().map(|a| &a.id))
        .chain(b.activities.iter().map(|a| &a.id))
        .chain(b.sources.iter().map(|a| &a.id))
        .chain(b.principals.iter().map(|a| &a.id))
        .chain(b.ai_keys.iter().map(|a| &a.id))
        .chain(b.subscriptions.iter().map(|a| &a.id));
    for id in ids {
        *seen.entry(id).or_default() += 1;
    }
    errors.extend(seen.iter().filter(|(_, n)| **n > 1).map(|(id, _)| format!("{id} is used twice")));

    let mut cite = |owner: &str, ids: &[String]| {
        for id in ids {
            if !records.contains_key(id) {
                errors.push(format!("{owner} cites {id}, which does not exist"));
            }
        }
    };
    for f in &b.findings {
        for s in &f.statements {
            cite(&f.id, &s.evidence);
        }
    }
    for a in &b.actions {
        cite(&a.id, &a.check_evidence);
    }
    for i in &b.incidents {
        for q in &i.questions {
            cite(&i.id, &q.evidence);
        }
        for s in &i.steps {
            cite(&i.id, &s.evidence);
        }
        for n in &i.nodes {
            cite(&i.id, &n.evidence);
        }
    }
    for p in &b.principals {
        cite(&p.id, &p.evidence);
    }
    for k in &b.ai_keys {
        cite(&k.id, &k.evidence);
    }

    let actions: BTreeSet<&str> = b.actions.iter().map(|a| a.id.as_str()).collect();
    for f in &b.findings {
        for a in &f.actions {
            if !actions.contains(a.as_str()) {
                errors.push(format!("{} names action {a}, which does not exist", f.id));
            }
        }
        let has = |k: StatementKind| f.statements.iter().any(|s| s.kind == k && !s.evidence.is_empty());
        if f.verdict == Verdict::Confirmed && !has(StatementKind::Fact) {
            errors.push(format!("{} is confirmed without a fact that has evidence", f.id));
        }
        if f.verdict == Verdict::Normal && !has(StatementKind::NormalBasis) {
            errors.push(format!("{} is judged normal without a reason that has evidence", f.id));
        }
        if change_of(b, f) == Change::Corrected && !has(StatementKind::Correction) {
            errors.push(format!("{} has a new verdict without a correction that has evidence", f.id));
        }
    }
    for a in &b.actions {
        let recorded = matches!(a.state, ActionState::Verified | ActionState::Contradicted);
        if recorded && (a.check_evidence.is_empty() || a.checked_at.is_none()) {
            errors.push(format!("{} claims a record of its state but names none", a.id));
        }
    }
    for i in &b.incidents {
        if b.finding(&i.finding).is_none() {
            errors.push(format!("{} belongs to {}, which does not exist", i.id, i.finding));
        }
        let nodes: BTreeSet<&str> = i.nodes.iter().map(|n| n.id.as_str()).collect();
        for e in &i.edges {
            if !nodes.contains(e.from.as_str()) || !nodes.contains(e.to.as_str()) {
                errors.push(format!("{} draws a line to a box that does not exist", i.id));
            }
        }
    }
    for a in &b.activities {
        if a.findings.iter().any(|f| b.finding(f).is_none()) {
            errors.push(format!("{} belongs to a finding that does not exist", a.id));
        }
    }
    if let Some(last) = b.history.last() {
        let now = Priority::ALL
            .map(|p| b.findings.iter().filter(|f| is_open(f) && f.priority == p).count() as u32);
        if last.values() != now {
            errors.push(format!(
                "the last point of the trend is {:?}, but the findings give {now:?}", last.values()
            ));
        }
    }
    if let (Some(prev), true) = (&b.previous, b.history.len() >= 2) {
        let then = Priority::ALL.map(|p| {
            prev.findings
                .iter()
                .filter(|f| {
                    f.priority == p
                        && f.verdict.is_risk()
                        && f.state == crate::model::FindingState::Open
                })
                .count() as u32
        });
        let shown = b.history[b.history.len() - 2].values();
        if shown != then {
            errors.push(format!(
                "the trend shows {shown:?} for the previous report, but its findings give {then:?}"
            ));
        }
        for p in &prev.findings {
            if p.state == crate::model::FindingState::Open && b.finding(&p.id).is_none() {
                errors.push(format!("{} was open in the previous report and is missing now", p.id));
            }
        }
    }
    if errors.is_empty() {
        Ok(out)
    } else {
        Err(StudioError::Facts(errors))
    }
}
