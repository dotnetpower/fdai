// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Evidence lines for the complete ledger counts and the targets that the question names.

use super::*;
use crate::repos::chat::{ChatIncidentRow, ChatNamedTarget};

const LISTED_INCIDENTS: usize = 6;
const LISTED_CLOSED_INCIDENTS: usize = 3;
const LISTED_APPROVAL_GROUPS: usize = 8;
const LISTED_TARGET_RULES: usize = 6;
const LISTED_TARGET_NEIGHBORS: usize = 12;
pub(super) const LISTED_SUBSCRIPTIONS: usize = 20;

fn joined(rows: &[(String, i64)]) -> String {
    rows.iter()
        .map(|(name, count)| format!("{name}={count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn or_unmeasured(value: Option<i64>) -> String {
    value.map_or_else(|| String::from("unmeasured"), |n| n.to_string())
}

/// Totals that hold whatever the capped lists further down show.
pub(super) fn ledger_census_lines(ev: &ChatDbEvidence, fmt_kst: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut lines = vec![String::from(
        "\n[LEDGER CENSUS] Complete counts. The lists below are capped, so never count their rows.",
    )];
    if ev.unmeasured.iter().any(|(_, en)| *en == "incidents") {
        lines.push(String::from("- Incidents: unmeasured (the read failed)"));
    } else if ev.census.incident_groups.is_some() {
        lines.push(format!(
            "- Incidents: open={} of {} recorded; open_by_severity=[{}]; open_by_area=[{}]; open_by_state=[{}]",
            ev.incidents_open_total,
            ev.incidents_total,
            joined(&ev.census.open_incidents_by(|g| &g.severity)),
            joined(&ev.census.open_incidents_by(|g| &g.vertical)),
            joined(&ev.census.open_incidents_by(|g| &g.state)),
        ));
    } else {
        lines.push(format!(
            "- Incidents: open={} of {}; breakdown unmeasured",
            ev.incidents_open_total, ev.incidents_total
        ));
    }
    match &ev.census.approval_groups {
        Some(groups) => {
            let total: i64 = groups.iter().map(|g| g.count).sum();
            let legend = if groups.iter().any(|g| g.status == "expired") {
                " (expired = the approval window passed with no decision, so nothing ran)"
            } else {
                ""
            };
            lines.push(format!(
                "- Approval requests: recorded={total}, waiting={}{legend}; largest {} of {} groups:",
                ev.hil_pending_total,
                groups.len().min(LISTED_APPROVAL_GROUPS),
                groups.len()
            ));
            for g in groups.iter().take(LISTED_APPROVAL_GROUPS) {
                let window = if g.last_expires_at.is_empty() {
                    String::new()
                } else {
                    format!(" last_window_end={}", fmt_kst(&g.last_expires_at))
                };
                lines.push(format!(
                    "  - status={} count={} action={} rule={}{window}",
                    g.status, g.count, g.action_type, g.rule_id
                ));
            }
        }
        None => lines.push(format!(
            "- Approval requests: waiting={}; breakdown unmeasured",
            ev.hil_pending_total
        )),
    }
    let by_subscription = &ev.census.resources_by_subscription;
    if !by_subscription.is_empty() {
        let shown = by_subscription.len().min(LISTED_SUBSCRIPTIONS);
        lines.push(format!(
            "- Azure resources by subscription (largest {shown} of {}): {}",
            by_subscription.len(),
            joined(&by_subscription[..shown])
        ));
    }
    lines.extend(state_check_lines(ev, fmt_kst));
    // The samples are what an answer could mistake for the bill.
    if let Some(samples) = ev.census.cost_samples.filter(|n| *n > 0 && ev.focus_cost_export_count == 0) {
        lines.push(format!(
            "- Azure cost total: unmeasured (partial per-resource samples={}). Never state a total, a sum of samples or 0.",
            samples
        ));
    }
    lines
}

/// How current the resource states are. A state from a subscription that is not read is not the present.
fn state_check_lines(ev: &ChatDbEvidence, fmt_kst: &dyn Fn(&str) -> String) -> Vec<String> {
    let census = &ev.census;
    if census.states_checked_at.is_empty() {
        return Vec::new();
    }
    if census.late_subscriptions.is_empty() {
        return vec![format!(
            "- Resource states: every subscription was read from Azure at {} or later, so the states are current",
            fmt_kst(&census.states_checked_at)
        )];
    }
    let shown: Vec<String> = census
        .late_subscriptions
        .iter()
        .take(LISTED_SUBSCRIPTIONS)
        .map(|(name, at)| format!("{name} (last read {})", fmt_kst(at)))
        .collect();
    vec![format!(
        "- Resource states: collection is late for {} subscription(s): {}. Their states can have changed since. Never call such a resource normal or running now; say when its state was last checked.",
        census.late_subscriptions.len(),
        shown.join(", ")
    )]
}

fn named_target_lines(target: &ChatNamedTarget, fmt_kst: &dyn Fn(&str) -> String) -> Vec<String> {
    let mut lines = vec![format!(
        "- {}: current_inventory={}, incidents={}, recorded_changes={}",
        target.name,
        match target.in_current_inventory {
            Some(true) => "present",
            Some(false) => "absent",
            None => "unmeasured",
        },
        or_unmeasured(target.incidents_total),
        or_unmeasured(target.changes_total),
    )];
    if let Some(r) = &target.resource {
        lines.push(format!(
            "  - resource: type={}, group={}, location={}, state={}{}",
            r.resource_type,
            r.resource_group,
            r.location,
            if r.state.is_empty() { "unmeasured" } else { &r.state },
            match (r.state_checked_at.is_empty(), r.state_is_late) {
                (true, _) => String::new(),
                (_, false) => format!(", state_checked={}", fmt_kst(&r.state_checked_at)),
                (_, true) => format!(
                    ", state_checked={} (collection is late: the state can have changed since, so do not call it current)",
                    fmt_kst(&r.state_checked_at)
                ),
            }
        ));
        lines.extend(named_target_relation_lines(target));
    }
    if let Some(findings) = &target.findings {
        let total: i64 = findings.iter().map(|(_, _, n)| n).sum();
        let rules: Vec<String> = findings
            .iter()
            .take(LISTED_TARGET_RULES)
            .map(|(rule, severity, n)| format!("{rule} ({severity})={n}"))
            .collect();
        lines.push(format!("  - open rule violations={total}: [{}]", rules.join("; ")));
    }
    for i in &target.incidents {
        lines.push(format!(
            "  - incident {} state={} severity={} area={} opened={} | {}",
            i.incident_number,
            i.state,
            i.severity,
            i.vertical,
            fmt_kst(&i.opened_at),
            i.title
        ));
    }
    if !target.changes.is_empty() {
        lines.push(format!(
            "  - latest {} of {} changes:",
            target.changes.len(),
            or_unmeasured(target.changes_total)
        ));
    }
    for c in &target.changes {
        lines.push(format!(
            "    - {} at {} | {}",
            c.change_type,
            fmt_kst(&c.effective_at),
            c.name
        ));
    }
    lines
}

/// The recorded relations of one resource, grouped by direction. A resource that depends on the
/// target is what a failure of the target reaches first.
fn named_target_relation_lines(target: &ChatNamedTarget) -> Vec<String> {
    let Some(total) = target.links_total else {
        return vec![String::from("  - relations: unmeasured (the read failed)")];
    };
    if target.links.is_empty() {
        return vec![String::from(
            "  - relations: none recorded. This does not prove that nothing uses it; say that the reach is not known.",
        )];
    }
    let mut lines = vec![format!(
        "  - relations recorded in the inventory: {total}{}",
        if target.links.len() < usize::try_from(total).unwrap_or(usize::MAX) {
            format!(" (first {} below)", target.links.len())
        } else {
            String::new()
        }
    )];
    let mut groups: std::collections::BTreeMap<(bool, &str, &str), Vec<&str>> = std::collections::BTreeMap::new();
    for link in &target.links {
        groups
            .entry((link.outbound, &link.link_type, &link.other_type))
            .or_default()
            .push(&link.other_name);
    }
    for ((outbound, link_type, other_type), names) in groups {
        let listed = names.iter().take(LISTED_TARGET_NEIGHBORS).copied().collect::<Vec<_>>().join(", ");
        let more = names.len().saturating_sub(LISTED_TARGET_NEIGHBORS);
        let more = if more > 0 { format!(", and {more} more") } else { String::new() };
        let (count, name) = (names.len(), &target.name);
        lines.push(if outbound {
            format!("    - {name} --{link_type}--> {count} {other_type}: [{listed}{more}]")
        } else {
            format!("    - {count} {other_type}: [{listed}{more}] --{link_type}--> {name}")
        });
    }
    lines
}

/// Names from the inventory that the relation lines above mention.
pub(super) fn named_target_identifiers(ev: &ChatDbEvidence) -> Vec<String> {
    let mut names = Vec::new();
    for target in &ev.census.named_targets {
        names.extend(target.resource.iter().map(|r| r.resource_group.clone()));
        names.extend(target.links.iter().map(|l| l.other_name.clone()));
        names.extend(target.findings.iter().flatten().map(|(rule, _, _)| rule.clone()));
    }
    names.retain(|n| !n.is_empty());
    names
}

/// What the whole ledger holds about the identifiers in the question. An identifier without any
/// record is reported as such, which is stronger than "not in the recent list".
pub(super) fn named_target_evidence_lines(
    ev: &ChatDbEvidence,
    fmt_kst: &dyn Fn(&str) -> String,
) -> Vec<String> {
    if ev.census.named_targets.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![String::from(
        "\n[NAMED TARGETS] Exact lookup over the current inventory, the whole incident ledger and the whole change history (no time limit). absent + changes = the target existed and is gone; absent + 0 incidents + 0 changes = FDAI has no record of it.",
    )];
    for target in &ev.census.named_targets {
        lines.extend(named_target_lines(target, fmt_kst));
    }
    lines
}

pub(super) fn incident_list_lines(
    ev: &ChatDbEvidence,
    relevant: &[&ChatIncidentRow],
    fmt_kst: &dyn Fn(&str) -> String,
) -> Vec<String> {
    if relevant.is_empty() {
        return if ev.incidents_total > 0 {
            vec![format!(
                "\nNote: none of the {} recorded incidents ({} open) is about this question's target. Do not attribute them to it.",
                ev.incidents_total, ev.incidents_open_total
            )]
        } else {
            Vec::new()
        };
    }
    let (open, closed): (Vec<&ChatIncidentRow>, Vec<&ChatIncidentRow>) = relevant
        .iter()
        .copied()
        .partition(|i| crate::repos::chat::is_open_incident_state(&i.state));
    let mut lines = Vec::new();
    for (label, rows, cap, total) in [
        ("Open incidents, most severe first", open, LISTED_INCIDENTS, ev.incidents_open_total),
        (
            "Closed incidents, latest first",
            closed,
            LISTED_CLOSED_INCIDENTS,
            ev.incidents_total - ev.incidents_open_total,
        ),
    ] {
        if rows.is_empty() {
            continue;
        }
        lines.push(format!("\n{label} (shown={} of total={total}):", rows.len().min(cap)));
        for i in rows.iter().take(cap) {
            lines.push(incident_line(i, fmt_kst));
        }
    }
    lines
}

fn incident_line(i: &ChatIncidentRow, fmt_kst: &dyn Fn(&str) -> String) -> String {
    format!(
        "- {} severity={} state={} target={} area={} opened={} | {}",
        i.incident_number,
        i.severity,
        i.state,
        i.target_resource,
        i.vertical,
        fmt_kst(&i.opened_at),
        i.title
    )
}

/// The alert and delivery ledgers, for a question about alerts or incidents.
pub(super) async fn fetch_alert_ledgers_if_asked(
    db: &crate::db::DbHandle,
    prompt: &str,
) -> Option<(Value, Value)> {
    let asked = is_operational_alert_prompt(prompt)
        || prompt.contains("인시던트")
        || prompt.contains("장애")
        || prompt.to_ascii_lowercase().contains("incident");
    if !asked {
        return None;
    }
    Some(tokio::join!(
        crate::repos::operations::fetch_alert_quality(db, None),
        crate::repos::operations::fetch_conversation_delivery(db),
    ))
}

/// The complete alert counts, the largest categories and the channel breakers.
pub(super) fn operational_alert_lines(aq: &Value, dlv: &Value) -> Vec<String> {
    let ack = aq.get("ack_summary").unwrap_or(&Value::Null);
    let count_of = |field: &str| {
        ack.get(field)
            .and_then(Value::as_u64)
            .map_or_else(|| String::from("unmeasured"), |n| n.to_string())
    };
    let (open_c, ack_c, res_c, tot_c) = (
        count_of("open"),
        count_of("acknowledged"),
        count_of("resolved"),
        count_of("total"),
    );
    let dlv_cnt = dlv.get("count").and_then(Value::as_u64).unwrap_or(0);
    let mut al_lines = vec![
        String::from("[LIVE OPERATIONAL ALERTS & CHANNEL BREAKER LEDGER (PostgreSQL measured · /operations/alert-quality, /settings/integrations?tab=delivery)]"),
        format!("- Operational alerts total: {tot_c} (open={open_c}, acknowledged={ack_c}, resolved={res_c}) | Outbound delivery receipts: {dlv_cnt}"),
    ];
    if let Some(sev) = ack.get("open_by_severity").and_then(Value::as_object) {
        let sev: Vec<String> = sev.iter().map(|(k, n)| format!("{k}={n}")).collect();
        al_lines.push(format!("- Open alerts by severity (complete): {}", sev.join(", ")));
    }
    if let Some(cats) = ack.get("open_by_category").and_then(Value::as_array) {
        al_lines.push(format!(
            "- Open alerts by category (largest {} of {} groups):",
            cats.len().min(8),
            cats.len()
        ));
        for c in cats.iter().take(8) {
            al_lines.push(format!(
                "  - {} [{}]: {}",
                c.get("category").and_then(Value::as_str).unwrap_or(""),
                c.get("severity").and_then(Value::as_str).unwrap_or(""),
                c.get("count").and_then(Value::as_i64).unwrap_or(0)
            ));
        }
    }
    al_lines.extend(alert_quality_lines(aq.get("measured_quality").unwrap_or(&Value::Null)));
    if let Some(brks) = dlv.get("breakers").and_then(Value::as_array) {
        for b in brks.iter().take(4) {
            let ch = b.get("channel_kind").and_then(Value::as_str).unwrap_or("");
            let mode = b.get("mode").and_then(Value::as_str).unwrap_or("");
            let reason = b.get("reason").and_then(Value::as_str).unwrap_or("");
            if !ch.is_empty() {
                al_lines.push(format!("  - Channel breaker [{ch}]: mode={mode}, reason={reason}"));
            }
        }
    }
    if let Some(op_list) = aq.get("operational_alerts").and_then(Value::as_array) {
        for a in op_list.iter().filter(|x| x.get("state").and_then(Value::as_str) == Some("open")).take(6) {
            let sev = a.get("severity").and_then(Value::as_str).unwrap_or("high");
            let cat = a.get("category").and_then(Value::as_str).unwrap_or("");
            let title = a.get("title").and_then(Value::as_str).unwrap_or("");
            al_lines.push(format!("  - Open alert example, latest first [{sev}] {cat}: {title}"));
        }
    }
    al_lines.push(String::from("- Cite the exact alert and channel breaker numbers above. A count is unmeasured only where it says so."));
    al_lines
}

/// How useful the recent alerts were, with the kinds that repeated most.
fn alert_quality_lines(quality: &Value) -> Vec<String> {
    let total = &quality["total"];
    if total["raised"].as_i64().unwrap_or(0) == 0 {
        return Vec::new();
    }
    let expected = total["expected_pct"].as_f64().map_or_else(
        || String::from("unmeasured, because no person judged an alert"),
        |share| format!("{share}% of {} judged", total["judged"]),
    );
    let mut lines = vec![format!(
        "- Alert quality, last {} days: raised={}, the same alert again={}, ended without a person={}, open for more than a day={}, answered by a person={}, closed together without a look at each one={}, expected work={expected}",
        quality["window_days"], total["raised"], total["repeated"], total["ended_alone"], total["open_over_a_day"], total["answered"],
        total["closed_together"].as_i64().unwrap_or(0)
    )];
    let mut kinds: Vec<&Value> = quality["kinds"].as_array().into_iter().flatten().collect();
    kinds.sort_by_key(|kind| std::cmp::Reverse(kind["repeated"].as_i64().unwrap_or(0)));
    for kind in kinds.iter().take(3).filter(|kind| kind["repeated"].as_i64().unwrap_or(0) > 0) {
        lines.push(format!(
            "  - Repeats most: {} raised={}, the same alert again={}",
            kind["category"].as_str().unwrap_or(""), kind["raised"], kind["repeated"]
        ));
    }
    lines
}

/// Identifiers inside the alert evidence, so that quoting one is not taken for an invention.
pub(super) fn operational_alert_identifiers(aq: &Value) -> Vec<String> {
    let mut ids = std::collections::BTreeSet::new();
    for alert in aq.get("operational_alerts").and_then(Value::as_array).into_iter().flatten() {
        for field in ["category", "title"] {
            let text = alert.get(field).and_then(Value::as_str).unwrap_or("");
            ids.extend(
                text.split(|c: char| !c.is_ascii_alphanumeric() && !"-_./".contains(c))
                    .map(|token| token.trim_matches(|c: char| "-_./".contains(c)))
                    .filter(|token| token.len() > 3 && token.contains(['-', '_', '.', '/']))
                    .map(String::from),
            );
        }
    }
    ids.into_iter().collect()
}

/// How sure an inference may sound. The levels follow from the evidence, not from the wording, so
/// two answers over the same evidence claim the same confidence.
pub(super) const INFERENCE_CONFIDENCE_CONTRACT: &str = "[INFERENCE CONFIDENCE]\n\
    - Keep facts and inference in separate sentences. A fact is a value in the evidence. Everything else is inference.\n\
    - For each inference name the evidence it rests on and one level. high: a recorded change, state transition or incident on the same target supports it, and its time comes before the effect. medium: a recorded relationship connects the target and the effect, but no such event does. low: only a shared name, resource group or type suggests it.\n\
    - Say high/medium/low as 높음/보통/낮음 in Korean. A relationship or two events close in time are not proof of a cause, so call the cause confirmed only when the evidence says so.\n\
    - If the evidence supports no level, say that the cause or impact is not known yet and name the one read-only check that would settle it.\n";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::chat::{
        ChatApprovalGroup, ChatIncidentGroup, ChatLedgerCensus, ChatNamedChange,
    };

    fn kst(iso: &str) -> String {
        format!("<{iso}>")
    }

    fn incident(number: &str, state: &str) -> ChatIncidentRow {
        ChatIncidentRow {
            incident_number: number.into(),
            state: state.into(),
            severity: "high".into(),
            ..Default::default()
        }
    }

    fn evidence() -> ChatDbEvidence {
        ChatDbEvidence {
            incidents_total: 63,
            incidents_open_total: 61,
            incidents: (0..25).map(|n| incident(&format!("INC-{n}"), "open")).collect(),
            census: ChatLedgerCensus {
                incident_groups: Some(vec![
                    ChatIncidentGroup {
                        state: "open".into(),
                        severity: "high".into(),
                        vertical: "resilience".into(),
                        count: 61,
                    },
                    ChatIncidentGroup {
                        state: "resolved".into(),
                        severity: "high".into(),
                        vertical: "resilience".into(),
                        count: 2,
                    },
                ]),
                approval_groups: Some(vec![ChatApprovalGroup {
                    status: "expired".into(),
                    count: 20,
                    ..Default::default()
                }]),
                cost_samples: Some(285),
                resources_by_subscription: vec![("sub-a".into(), 606), ("sub-b".into(), 249)],
                named_targets: vec![ChatNamedTarget {
                    name: "aks-sample-01".into(),
                    in_current_inventory: Some(false),
                    incidents_total: Some(0),
                    changes_total: Some(14),
                    changes: vec![ChatNamedChange {
                        change_type: "delete".into(),
                        effective_at: "2026-01-02T03:04:05Z".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn totals_come_from_the_census_and_not_from_the_capped_list() {
        let ev = evidence();
        let text = ledger_census_lines(&ev, &kst).join("\n");
        assert!(text.contains("open=61 of 63 recorded; open_by_severity=[high=61]"), "{text}");
        assert!(text.contains("recorded=20, waiting=0"), "{text}");
        assert!(text.contains("status=expired count=20"), "{text}");
        assert!(text.contains("Azure cost total: unmeasured"), "{text}");
        assert!(text.contains("by subscription (largest 2 of 2): sub-a=606, sub-b=249"), "{text}");

        let relevant: Vec<_> = ev.incidents.iter().collect();
        let listed = incident_list_lines(&ev, &relevant, &kst).join("\n");
        assert!(listed.contains("shown=6 of total=61"), "{listed}");
    }

    #[test]
    fn identifiers_quoted_from_an_alert_are_evidence() {
        let aq = serde_json::json!({"operational_alerts": [
            {"category": "rule_violation", "title": "Rule (fdai.mon.sample-14): vm-sample-01 is down."}
        ]});
        assert_eq!(
            operational_alert_identifiers(&aq),
            ["fdai.mon.sample-14", "rule_violation", "vm-sample-01"]
        );
        assert!(operational_alert_identifiers(&serde_json::Value::Null).is_empty());
    }

    #[test]
    fn a_failed_read_is_unmeasured_and_not_zero() {
        let text = ledger_census_lines(&ChatDbEvidence::default(), &kst).join("\n");
        assert!(text.contains("breakdown unmeasured"), "{text}");
        assert!(text.contains("waiting=0; breakdown unmeasured"), "{text}");
        assert!(!text.contains("Azure cost total"), "{text}");

        let failed = ChatDbEvidence { unmeasured: vec![("인시던트", "incidents")], ..Default::default() };
        let text = ledger_census_lines(&failed, &kst).join("\n");
        assert!(text.contains("Incidents: unmeasured") && !text.contains("open=0"), "{text}");
    }

    #[test]
    fn a_state_that_was_not_read_lately_is_not_called_current() {
        let mut ev = evidence();
        assert!(!ledger_census_lines(&ev, &kst).join("\n").contains("Resource states"), "nothing is recorded");
        ev.census.states_checked_at = "2026-01-02T03:04:05Z".into();
        let text = ledger_census_lines(&ev, &kst).join("\n");
        assert!(text.contains("read from Azure at <2026-01-02T03:04:05Z> or later"), "{text}");
        ev.census.late_subscriptions = vec![("sub-a".into(), "2026-01-02T03:04:05Z".into())];
        let text = ledger_census_lines(&ev, &kst).join("\n");
        assert!(text.contains("late for 1 subscription(s): sub-a (last read <2026-01-02T03:04:05Z>)"), "{text}");
        assert!(!text.contains("the states are current"), "{text}");

        ev.census.named_targets[0].resource = Some(crate::repos::chat::ChatNamedResource {
            state: "running".into(),
            state_checked_at: "2026-01-02T03:04:05Z".into(),
            state_is_late: true,
            ..Default::default()
        });
        let text = named_target_evidence_lines(&ev, &kst).join("\n");
        assert!(text.contains("state=running, state_checked=<2026-01-02T03:04:05Z> (collection is late"), "{text}");
    }

    #[test]
    fn a_deleted_target_keeps_its_change_history() {
        let text = named_target_evidence_lines(&evidence(), &kst).join("\n");
        assert!(text.contains("aks-sample-01: current_inventory=absent, incidents=0, recorded_changes=14"), "{text}");
        assert!(text.contains("latest 1 of 14 changes"), "{text}");
        assert!(text.contains("delete at <2026-01-02T03:04:05Z>"), "{text}");
        assert!(named_target_evidence_lines(&ChatDbEvidence::default(), &kst).is_empty());
    }

    #[test]
    fn open_and_closed_incidents_are_listed_apart_with_their_own_totals() {
        let ev = evidence();
        let (open, resolved) = (incident("INC-1", "open"), incident("INC-2", "resolved"));
        let mixed = incident_list_lines(&ev, &[&open, &resolved], &kst).join("\n");
        assert!(mixed.contains("(shown=1 of total=61):\n- INC-1"), "{mixed}");
        assert!(mixed.contains("(shown=1 of total=2):\n- INC-2"), "{mixed}");
        let only_resolved = incident_list_lines(&ev, &[&resolved], &kst).join("\n");
        assert!(only_resolved.contains("INC-2 severity=high state=resolved"), "{only_resolved}");
        let none = incident_list_lines(&ev, &[], &kst).join("\n");
        assert!(none.contains("none of the 63 recorded incidents (61 open)"), "{none}");
    }
}
