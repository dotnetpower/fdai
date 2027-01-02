// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What each action type has shown before it may make real changes, for the console and the reports.
//!
//! The numbers come from the same query and limits that Core uses for its decision. A value that
//! nobody measured stays `null`, and the reports say so.

use super::*;
use fdai_agents::promotion::{evidence_sql, Evidence};

/// How many action types a report lists.
const REPORT_ROWS: usize = 12;

/// The evidence of all action types, or `None` when it cannot be read.
pub(super) async fn fetch_evidence(db: &DbHandle) -> Option<Vec<Evidence>> {
    let rows = db.query_single_readonly(&evidence_sql()).await.ok()?.rows;
    let mut evidence: Vec<Evidence> = rows.iter().map(|row| Evidence::from_row(row)).collect();
    // The action types that are closest to real changes come first, because reports list only some.
    evidence.sort_by_key(|e| {
        (!e.enforced, !e.is_ready(), -e.decided, !e.is_executable(), e.action_type.clone())
    });
    Some(evidence)
}

pub(super) fn gate_row(evidence: &Evidence) -> Value {
    json!({
        "action_type_name": evidence.action_type,
        "current_mode": evidence.mode(),
        "overridden": evidence.overridden,
        "at_change": evidence.at_change,
        "returned": evidence.returned,
        "ready": evidence.is_ready(),
        "executable": evidence.is_executable(),
        "outlook": fdai_agents::outlook::of(&evidence.action_type),
        "sample_count": evidence.decided,
        "agreed_count": evidence.agreed,
        "accuracy": evidence.accuracy(),
        "shadow_days": evidence.days,
        "min_shadow_samples": evidence.min_samples,
        "min_accuracy": evidence.min_accuracy,
        "min_shadow_days": evidence.min_days,
        // No agent counts policy escapes for each action type.
        "policy_escapes": Value::Null,
    })
}

fn is_enforced(row: &Value) -> bool {
    row["current_mode"] == "enforce"
}

/// The promotion part of a report. `measured` is false when the evidence could not be read.
pub fn report_promotion_gates(gates: &Value) -> Value {
    let rows = gates["rows"].as_array().map(Vec::as_slice).unwrap_or_default();
    let enforced = rows.iter().filter(|row| is_enforced(row)).count();
    let ready = rows.iter().filter(|row| !is_enforced(row) && row["ready"] == true).count();
    json!({
        "measured": gates["measurement_status"] == "measured" && !rows.is_empty(),
        "total": rows.len(),
        "enforced": enforced,
        "ready": ready,
        "blocked": rows.len() - enforced - ready,
        "rows": rows.iter().take(REPORT_ROWS).collect::<Vec<_>>(),
    })
}

/// How many action types are in each state, for one table cell.
pub fn gate_totals_text(gates: &Value, en: bool) -> String {
    if gates["measured"] != true {
        return String::from(if en { "Not measured" } else { "측정 안 됨" });
    }
    let [on, ready, watch] = ["enforced", "ready", "blocked"].map(|key| gates[key].as_u64().unwrap_or(0));
    if en {
        format!("{on} make real changes · {ready} ready · {watch} observe only")
    } else {
        format!("실제 변경 {on} · 켤 수 있음 {ready} · 관찰만 {watch}")
    }
}

pub fn gate_state_text(row: &Value, en: bool) -> &'static str {
    match (is_enforced(row), row["ready"] == true, en) {
        (true, _, true) if row["overridden"] == true => "Real changes (turned on early)",
        (true, _, false) if row["overridden"] == true => "실제 변경(미리 켬)",
        (true, _, true) => "Real changes",
        (true, _, false) => "실제 변경",
        // FDAI took it back after a change went wrong, which a reader must not miss.
        (_, _, true) if row["returned"].is_object() => "Observe only (returned after a change went wrong)",
        (_, _, false) if row["returned"].is_object() => "관찰만(변경이 잘못되어 되돌림)",
        (_, true, true) => "Ready to turn on",
        (_, true, false) => "켤 수 있음",
        (_, _, true) => "Observe only",
        (_, _, false) => "관찰만",
    }
}

/// The evidence of one action type next to its limits.
pub fn gate_evidence_text(row: &Value, en: bool) -> String {
    let missing = if en { "not measured" } else { "측정 안 됨" };
    let percent = |value: &Value| match value.as_f64() {
        // Rounded down, so 99.96% does not look like full agreement.
        Some(share) => format!("{}%", (share * 1000.0 + 1e-9).floor() / 10.0),
        None => String::from(missing),
    };
    let count = |value: &Value, unit: &str| match value.as_i64() {
        Some(1) if en => format!("1{}", unit.trim_end_matches('s')),
        Some(count) => format!("{count}{unit}"),
        None => String::from(missing),
    };
    let (samples, accuracy, days, escapes) =
        (&row["sample_count"], &row["accuracy"], &row["shadow_days"], &row["policy_escapes"]);
    let (min_samples, min_accuracy, min_days) =
        (&row["min_shadow_samples"], &row["min_accuracy"], &row["min_shadow_days"]);
    if en {
        format!(
            "Reviewed {} (needs {}) · agreement {} (needs {}) · observed {} (needs {}) · policy escapes {}",
            count(samples, ""), count(min_samples, ""), percent(accuracy), percent(min_accuracy),
            count(days, " days"), count(min_days, " days"), count(escapes, ""),
        )
    } else {
        format!(
            "검토 {} (최소 {}) · 동의 {} (최소 {}) · 관찰 {} (최소 {}) · 정책 이탈 {}",
            count(samples, "건"), count(min_samples, "건"), percent(accuracy), percent(min_accuracy),
            count(days, "일"), count(min_days, "일"), count(escapes, "건"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(name: &str, decided: i64, agreed: i64, days: Option<i64>, enforced: bool) -> Value {
        let cell = |value: String| Some(value);
        gate_row(&Evidence::from_row(&[
            cell(name.into()), cell("30".into()), cell("0.95".into()), cell("14".into()),
            cell(decided.to_string()), cell(agreed.to_string()), days.map(|d| d.to_string()),
            enforced.then(|| String::from("enforce")),
        ]))
    }

    fn report(rows: Vec<Value>) -> Value {
        report_promotion_gates(&json!({"measurement_status": "measured", "rows": rows}))
    }

    #[test]
    fn a_report_shows_the_real_evidence() {
        let row = evidence("remediate.tag-add", 40, 39, Some(21), false);
        assert_eq!(gate_state_text(&row, false), "켤 수 있음");
        assert_eq!(
            gate_evidence_text(&row, false),
            "검토 40건 (최소 30건) · 동의 97.5% (최소 95%) · 관찰 21일 (최소 14일) · 정책 이탈 측정 안 됨"
        );
        let gates = report(vec![
            evidence("ops.start-vm", 50, 50, Some(30), true),
            row,
            evidence("ops.scale-in", 3, 3, Some(2), false),
        ]);
        assert_eq!(gate_totals_text(&gates, false), "실제 변경 1 · 켤 수 있음 1 · 관찰만 1");
    }

    #[test]
    fn a_report_marks_what_an_owner_turned_on_early() {
        let mut row = evidence("ops.start-vm", 3, 3, Some(2), true);
        assert_eq!(gate_state_text(&row, false), "실제 변경");
        row["overridden"] = json!(true);
        assert_eq!(gate_state_text(&row, false), "실제 변경(미리 켬)");
        assert_eq!(gate_state_text(&row, true), "Real changes (turned on early)");
        let mut back = evidence("ops.start-vm", 40, 40, Some(30), false);
        back["returned"] = json!({"cause": "failed"});
        assert_eq!(gate_state_text(&back, false), "관찰만(변경이 잘못되어 되돌림)");
    }

    #[test]
    fn a_report_says_what_nobody_measured() {
        let row = evidence("ops.scale-in", 0, 0, None, false);
        assert_eq!(
            gate_evidence_text(&row, true),
            "Reviewed 0 (needs 30) · agreement not measured (needs 95%) · observed not measured \
             (needs 14 days) · policy escapes not measured"
        );
        let unread = report_promotion_gates(&json!({"measurement_status": "not-measured"}));
        assert_eq!(gate_totals_text(&unread, true), "Not measured");
        assert_eq!(gate_totals_text(&unread, false), "측정 안 됨");
    }

    #[test]
    fn totals_count_every_action_type_although_a_report_lists_only_some() {
        let rows = (0..70).map(|n| evidence(&format!("a.{n}"), 0, 0, None, false)).collect();
        let gates = report(rows);
        assert_eq!((gates["total"].as_u64(), gates["blocked"].as_u64()), (Some(70), Some(70)));
        assert_eq!(gates["rows"].as_array().map(Vec::len), Some(REPORT_ROWS));
    }
}
