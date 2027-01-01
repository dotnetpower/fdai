// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What FDAI did in the last thirty days, and whether each change kept to the safety rules.

use crate::repos::evidence::fmt_ko_num as grouped;
use super::*;
use crate::repos::recorded_changes::{change_actor_sql, recorded_change_where_sql};

/// Records of the runs of Thor. A run keeps one record for each step.
const RUN_STEPS_SQL: &str = "action_kind LIKE 'agent.action\\_run.%' \
     AND created_at >= now() - interval '30 days'";

/// Steps that only a run reaches whose change was sent to the executor.
const SENT_STATES_SQL: &str = "('executing', 'executed', 'succeeded', 'unverified', 'effect_missing', \
     'drill_observed', 'stopped', 'rolling_back', 'rolled_back')";

/// Resource that an approval request targets.
const HIL_TARGET_SQL: &str = "COALESCE(value->'action'->>'target_resource_ref', value->>'target_resource_ref', '')";

/// One safety rule. `share` counts the cases that kept to it.
struct Guard {
    code: &'static str,
    title: &'static str,
    title_en: &'static str,
    /// `(kept, judged)`, or `None` when nothing collects this fact.
    share: Option<(i64, i64)>,
    /// Lowest percentage that passes.
    passes_from: f64,
    /// Outcome below `passes_from`.
    below: &'static str,
    detail_ko: String,
    detail: String,
    threshold: &'static str,
}

impl Guard {
    /// Without a case there is nothing to judge. That is not a pass and not zero.
    fn to_value(&self) -> Value {
        let pct = self.share.and_then(|(kept, judged)| pct_rounded(kept, judged));
        let (status, measurement) = match (self.share, pct) {
            (None, _) => ("not-measured", "not-collected"),
            (Some(_), None) => ("not-measured", "no-case"),
            (Some((kept, judged)), Some(pct)) => {
                let passes = if self.passes_from >= 100.0 { kept == judged } else { pct >= self.passes_from };
                (if passes { "pass" } else { self.below }, "measured")
            }
        };
        json!({
            "code": self.code,
            "title": self.title,
            "title_en": self.title_en,
            "status": status,
            "measurement": measurement,
            "value_pct": pct,
            "kept": self.share.map(|(kept, _)| kept),
            "judged": self.share.map(|(_, judged)| judged),
            "detail": self.detail,
            "detail_ko": self.detail_ko,
            "threshold": self.threshold
        })
    }
}

/// The changes and checks of `scope`: `all`, a subscription or a resource group. The catalog and the
/// comparison with the bill have no subscription and always cover all of them.
pub async fn fetch_control_assurance(db: &DbHandle, scope: &str) -> Value {
    let in_scope = and_in_scope_sql("COALESCE(entry->>'resource_ref', '')", scope);
    let audit_sql = format!(
        "SELECT count(*), \
           count(*) FILTER (WHERE mode = 'shadow'), \
           count(*) FILTER (WHERE mode = 'enforce'), \
           count(*) FILTER (WHERE action_kind = 'hil.requested'), \
           count(*) FILTER (WHERE action_kind = 'hil.timeout'), \
           count(*) FILTER (WHERE action_kind IN ('hil.approved', 'hil.rejected', 'hil.resolved', 'hil.completed')) \
         FROM audit_log WHERE created_at >= now() - interval '30 days'{in_scope}"
    );
    let run_cte = format!(
        "step AS (SELECT entry->>'run_id' AS id, substring(action_kind from 18) AS state, seq, \
             entry->>'route' AS route, COALESCE(entry->>'approver', '') AS approver, \
             entry->>'drill' = 'true' AS drill, entry->>'action_type' AS action_type, \
             jsonb_typeof(entry->'impact') = 'object' AS limited \
           FROM audit_log WHERE {RUN_STEPS_SQL}{in_scope}), \
         run AS (SELECT id, (array_agg(state ORDER BY seq DESC))[1] AS state, \
             (array_agg(route ORDER BY seq DESC))[1] AS route, \
             max(action_type) AS action_type, \
             bool_or(approver <> '') AS approved, COALESCE(bool_or(drill), false) AS drill, \
             COALESCE(bool_or(limited), false) AS limited, \
             bool_or(state IN {SENT_STATES_SQL}) AS sent, \
             bool_or(state = 'succeeded') AS succeeded \
           FROM step WHERE id IS NOT NULL GROUP BY id)"
    );
    let runs_sql = format!(
        "WITH {run_cte} SELECT count(*), \
           count(*) FILTER (WHERE route = 'auto'), \
           count(*) FILTER (WHERE route = 'hil'), \
           count(*) FILTER (WHERE route IN ('deny', 'denied', 'block') OR state = 'rejected'), \
           count(*) FILTER (WHERE sent), \
           count(*) FILTER (WHERE sent AND succeeded), \
           count(*) FILTER (WHERE sent AND limited), \
           count(*) FILTER (WHERE sent AND (route = 'auto' OR approved)), \
           count(*) FILTER (WHERE drill) \
         FROM run"
    );
    let states_sql = format!(
        "WITH {run_cte} SELECT state, count(*) FROM run GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 30"
    );
    let undo_cte = format!(
        "undo AS (SELECT entry->>'run_id' AS id, max(entry->>'action_type') AS action_type, \
           bool_or(entry->>'state' = 'prepared') AS prepared, \
           COALESCE(bool_or(entry->>'drill' = 'true'), false) AS drill \
         FROM audit_log WHERE action_kind = 'agent.rollback' AND created_at >= now() - interval '30 days'{in_scope} \
         GROUP BY 1)"
    );
    let undo_sql = format!(
        "WITH {undo_cte} SELECT count(*) FILTER (WHERE NOT drill), \
           count(*) FILTER (WHERE NOT drill AND prepared), \
           (SELECT count(*) FROM agent_state WHERE key LIKE 'undo:%' \
              AND (value->>'at_s')::numeric > extract(epoch FROM now()) - 90 * 86400) FROM undo"
    );
    let undo_missing_sql = format!(
        "WITH {undo_cte} SELECT action_type, count(*) FROM undo WHERE NOT drill AND NOT prepared \
         GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 20"
    );
    let actions_sql = format!(
        "WITH {run_cte} SELECT action_type, count(*) FROM run WHERE state = 'awaiting_approval' \
         GROUP BY 1 ORDER BY 2 DESC, 1 LIMIT 20"
    );
    let catalog_sql = "SELECT \
           count(*) FILTER (WHERE object_type = 'Rule'), \
           count(*) FILTER (WHERE object_type = 'PolicyArtifact' AND properties->>'retired' IS NULL), \
           count(*) FILTER (WHERE object_type = 'ActionType' AND properties->>'retired' IS NULL), \
           count(*) FILTER (WHERE object_type = 'FrameworkControl' AND properties->>'retired' IS NULL), \
           count(*) FILTER (WHERE object_type = 'BenchmarkValidation'), \
           count(*) FILTER (WHERE object_type = 'BenchmarkValidation' AND properties->>'passed' = 'true') \
         FROM ontology_resource \
         WHERE object_type IN ('Rule', 'PolicyArtifact', 'ActionType', 'FrameworkControl', 'BenchmarkValidation')";
    let settled_sql = "SELECT count(*), count(*) FILTER (WHERE terminal) FROM cost_governance_settlement";
    // The stored totals cover every subscription, so one subscription is counted from its results.
    let baseline_sql = if scope == "all" {
        String::from("SELECT violated, checked_at FROM ( \
           SELECT (value->>'violated_count')::bigint AS violated, value->>'completed_at' AS checked_at, \
                  CASE WHEN key = 'baseline-evaluation:latest' THEN 0 ELSE 1 END AS prio, updated_at AS ts \
           FROM state_kv WHERE key = 'baseline-evaluation:latest' OR key LIKE 'baseline-evaluation:coverage:%' \
           UNION ALL \
           SELECT count(*) FILTER (WHERE state = 'open'), \
                  to_char(max(detected_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), 2, now() \
           FROM ontology_finding HAVING count(*) > 0 \
         ) AS source WHERE violated IS NOT NULL ORDER BY prio, ts DESC LIMIT 1")
    } else {
        format!(
            "SELECT count(*) FILTER (WHERE value->>'outcome' = 'violated'), COALESCE(max(value->>'evaluated_at'), '') \
             FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%'{}",
            and_in_scope_sql("COALESCE(value->>'resource_ref', '')", scope)
        )
    };
    let waiting_sql = format!(
        "SELECT count(*), count(*) FILTER (WHERE {}) FROM state_kv kv WHERE kv.key LIKE 'hil_park:%'{}",
        hil_park_pending_predicate_sql!(),
        and_in_scope_sql(HIL_TARGET_SQL, scope)
    );

    // Counted as the change history shows it, so both name the same changes.
    let who_sql = format!(
        "SELECT count(*), count(*) FILTER (WHERE {} <> '') FROM ontology_resource WHERE {} \
            AND properties->>'effective_at' >= to_char(now() - interval '30 days', 'YYYY-MM-DD'){}",
        change_actor_sql!("properties"),
        recorded_change_where_sql!(),
        and_in_scope_sql("COALESCE(properties->>'target_resource_id', '')", scope)
    );

    let (audit, runs, states, undo, undo_missing, actions, catalog, settled, baseline, waiting, who) = tokio::join!(
        db.query_single_readonly(&audit_sql),
        db.query_single_readonly(&runs_sql),
        db.query_single_readonly(&states_sql),
        db.query_single_readonly(&undo_sql),
        db.query_single_readonly(&undo_missing_sql),
        db.query_single_readonly(&actions_sql),
        db.query_single_readonly(catalog_sql),
        db.query_single_readonly(settled_sql),
        db.query_single_readonly(&baseline_sql),
        db.query_single_readonly(&waiting_sql),
        db.query_single_readonly(&who_sql),
    );
    let (Ok(audit), Ok(catalog)) = (audit, catalog) else {
        return db.not_measured(
            "overview",
            "/api/v1/overview/control-assurance",
            "postgres_unreachable",
        );
    };

    // `None` for a failed query, so that a failure never reads as "nothing happened".
    let first = |read: Result<fdai_adapter_postgres::PgQueryResult, String>| {
        read.ok().and_then(|read| read.rows.into_iter().next())
    };
    let at = |row: &Option<Vec<Option<String>>>, index: usize| {
        row.as_ref().map(|row| cell_i64(row, index).unwrap_or(0))
    };
    let counted = |read: Result<fdai_adapter_postgres::PgQueryResult, String>, name: &str| {
        read.ok().map(|read| {
            read.rows
                .iter()
                .map(|row| json!({name: cell_str(row, 0), "count": cell_i64(row, 1).unwrap_or(0)}))
                .collect::<Vec<_>>()
        })
    };
    let audit = first(Ok(audit));
    let catalog = first(Ok(catalog));
    let runs = first(runs);
    let undo = first(undo);
    let settled = first(settled);
    let baseline = first(baseline);
    let waiting = first(waiting);
    let who = first(who);
    let share = |kept: Option<i64>, judged: Option<i64>| kept.zip(judged);

    let total_events = at(&audit, 0).unwrap_or(0);
    let shadow_count = at(&audit, 1).unwrap_or(0);
    let enforce_count = at(&audit, 2).unwrap_or(0);
    let hil_requested = at(&audit, 3).unwrap_or(0);
    let hil_timeout = at(&audit, 4).unwrap_or(0);
    let hil_resolved = at(&audit, 5).unwrap_or(0);
    let hil_pending = match (at(&waiting, 0), at(&waiting, 1)) {
        (Some(all), Some(pending)) if all > 0 => pending,
        _ => (hil_requested - hil_timeout - hil_resolved).max(0),
    };

    let sent = at(&runs, 4);
    let allowed = at(&runs, 7);
    let verified = at(&runs, 5);
    let limited = at(&runs, 6);
    let undo_total = at(&undo, 0);
    let undo_ready = at(&undo, 1);
    let undo_tested = at(&undo, 2).unwrap_or(0);
    let settled_total = at(&settled, 0);
    let settled_done = at(&settled, 1);

    // The same sentence for every rule that only a change can break.
    let of_changes = |kept: Option<i64>, ko: &str, en: &str| match (sent, kept) {
        (Some(0), _) => (
            String::from("최근 30일 동안 FDAI가 실행한 변경이 없어 판단할 대상이 없습니다"),
            String::from("FDAI made no change in the last 30 days, so there is nothing to judge"),
        ),
        (Some(sent), Some(kept)) => (format!("실행한 변경 {sent}건 중 {kept}건 {ko}", sent = grouped(sent), kept = grouped(kept)), format!("{kept} of {sent} changes {en}", kept = grouped(kept), sent = grouped(sent))),
        _ => (String::from("실행 기록을 읽지 못했습니다"), String::from("The run records could not be read")),
    };
    let (allowed_ko, allowed_en) = of_changes(allowed, "승인 또는 자동 실행 허용", "were approved or allowed to run alone");
    let (verified_ko, verified_en) = of_changes(verified, "효과 확인", "had their effect confirmed");
    let (limited_ko, limited_en) = of_changes(limited, "영향 범위 확인", "had their impact checked first");
    let (undo_ko, undo_en) = match (undo_ready, undo_total) {
        (Some(ready), Some(total)) if total > 0 => (
            format!("제안한 조치 {total}건 중 {ready}건 준비", total = grouped(total), ready = grouped(ready)),
            format!("Ready for {ready} of {total} proposed actions", ready = grouped(ready), total = grouped(total)),
        ),
        (Some(_), Some(_)) => (
            String::from("최근 30일 동안 제안한 조치가 없습니다"),
            String::from("No action was proposed in the last 30 days"),
        ),
        _ => (String::from("되돌리기 기록을 읽지 못했습니다"), String::from("The undo records could not be read")),
    };
    let (settled_ko, settled_en) = match (settled_done, settled_total) {
        (Some(done), Some(total)) if total > 0 => (
            format!("절감 조치 {total}건 중 {done}건 청구서와 대조", total = grouped(total), done = grouped(done)),
            format!("{done} of {total} savings compared with the bill", done = grouped(done), total = grouped(total)),
        ),
        _ => (
            String::from("청구서와 대조할 절감 조치가 없습니다"),
            String::from("There is no saving to compare with the bill"),
        ),
    };

    let (changed, known) = (at(&who, 0), at(&who, 1));
    let (who_ko, who_en) = match (known, changed) {
        (Some(known), Some(changed)) if changed > 0 => (
            format!("Azure에서 바뀐 {changed}건 중 {known}건은 누가 바꿨는지 압니다", changed = grouped(changed), known = grouped(known)),
            format!("It is known who made {known} of {changed} changes in Azure", known = grouped(known), changed = grouped(changed)),
        ),
        (Some(_), Some(_)) => (
            String::from("최근 30일 동안 Azure에서 바뀐 기록이 없습니다"),
            String::from("No change in Azure was recorded in the last 30 days"),
        ),
        _ => (String::from("변경 기록을 읽지 못했습니다"), String::from("The change records could not be read")),
    };

    let guards = [
        Guard {
            code: "policy_escape_zero_guard",
            title: "허용된 변경만 실행",
            title_en: "Only allowed changes run",
            share: share(allowed, sent),
            passes_from: 100.0,
            below: "fail",
            detail_ko: allowed_ko,
            detail: allowed_en,
            threshold: "기준: 허용 없이 실행한 변경 0건",
        },
        Guard {
            code: "rollback_rehearsal_guard",
            title: "되돌릴 방법 준비",
            title_en: "Undo is prepared",
            share: share(undo_ready, undo_total),
            passes_from: 100.0,
            below: "warn",
            detail_ko: undo_ko,
            detail: undo_en,
            threshold: "기준: 제안한 조치 전체",
        },
        Guard {
            code: "effect_verification_guard",
            title: "실행 후 효과 확인",
            title_en: "The effect is confirmed",
            share: share(verified, sent),
            passes_from: 98.0,
            below: "warn",
            detail_ko: verified_ko,
            detail: verified_en,
            threshold: "기준: 98% 이상",
        },
        Guard {
            code: "blast_radius_limit_guard",
            title: "영향 범위 제한",
            title_en: "The impact is limited",
            share: share(limited, sent),
            passes_from: 100.0,
            below: "fail",
            detail_ko: limited_ko,
            detail: limited_en,
            threshold: "기준: 실행한 변경 전체",
        },
        Guard {
            code: "unattributed_effect_guard",
            title: "변경한 사람 확인",
            title_en: "Who made each change",
            share: share(known, changed),
            passes_from: 98.0,
            below: "warn",
            detail_ko: who_ko,
            detail: who_en,
            threshold: "기준: 98% 이상",
        },
        Guard {
            code: "external_settlement_guard",
            title: "절감액 청구서 대조",
            title_en: "Savings match the bill",
            share: share(settled_done, settled_total),
            passes_from: 98.0,
            below: "warn",
            detail_ko: settled_ko,
            detail: settled_en,
            threshold: "기준: 98% 이상",
        },
    ];

    let run_total = at(&runs, 0);
    let auto = at(&runs, 1);
    let approval = at(&runs, 2);
    let denied = at(&runs, 3);
    let other = run_total.map(|all| (all - auto.unwrap_or(0) - approval.unwrap_or(0)).max(0));
    let pct = |part: Option<i64>| part.zip(run_total).and_then(|(part, all)| pct_rounded(part, all));
    let settled_measured = settled_total.is_some_and(|total| total > 0);

    let data = json!({
        "window_days": 30,
        "filters": { "subscription": scope },
        "policy_escape_tolerance": 0,
        "policy_escape_observed": sent.zip(allowed).filter(|(sent, _)| *sent > 0).map(|(sent, allowed)| sent - allowed),
        "maturity": {
            "shadow_share": ratio_opt(shadow_count, total_events),
            "enforce_share": ratio_opt(enforce_count, total_events),
            "shadow_count": shadow_count,
            "enforce_count": enforce_count,
            "total_events": total_events,
            "recall_precedence": true
        },
        "guards": guards.iter().map(Guard::to_value).collect::<Vec<_>>(),
        "guard_boundaries": {
            "external_settlement_guard": {
                "measurement_state": if settled_measured { "measured" } else { "not-measured" },
                "recovery_route": "/settings/integrations"
            }
        },
        "undo": {
            "total": undo_total,
            "prepared": undo_ready,
            "tested_kinds": undo_tested,
            "missing_by_action": counted(undo_missing, "action_type")
        },
        "intervention_signals": {
            "hil_pending": hil_pending,
            "hil_requested_total": hil_requested,
            "hil_timeout_total": hil_timeout,
            "baseline_violated": at(&baseline, 0),
            "baseline_checked_at": baseline.as_ref().map(|row| cell_str(row, 1)),
            "hil_route": "/operations/hil-queue",
            "promotion_gates_route": "/governance/promotion-gates"
        },
        "catalog_counts": {
            "rules": at(&catalog, 0),
            "policy_artifacts": at(&catalog, 1),
            "action_types": at(&catalog, 2),
            "framework_controls": at(&catalog, 3),
            "benchmark_validations": at(&catalog, 4),
            "benchmark_passed": at(&catalog, 5)
        },
        "control_path": {
            "auto": auto,
            "approval": approval,
            "denied": denied,
            "deferred": other,
            "total": run_total,
            "sent": sent,
            "drills": at(&runs, 8),
            "auto_pct": pct(auto),
            "approval_pct": pct(approval),
            "deferred_pct": pct(other),
            "states": counted(states, "state"),
            "waiting_by_action": counted(actions, "action_type")
        }
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "data": data
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard(share: Option<(i64, i64)>) -> Value {
        Guard {
            code: "test", title: "", title_en: "", share, passes_from: 100.0, below: "fail",
            detail_ko: String::new(), detail: String::new(), threshold: "",
        }
        .to_value()
    }

    #[test]
    fn a_rule_without_a_case_is_neither_passed_nor_zero() {
        for (share, measurement) in [(None, "not-collected"), (Some((0, 0)), "no-case")] {
            let value = guard(share);
            assert_eq!(value["status"], "not-measured", "{value}");
            assert_eq!(value["measurement"], measurement, "{value}");
            assert!(value["value_pct"].is_null(), "{value}");
        }
    }

    #[test]
    fn one_case_in_a_thousand_that_broke_the_rule_is_not_rounded_away() {
        assert_eq!(guard(Some((9999, 10000)))["status"], "fail");
        assert_eq!(guard(Some((10000, 10000)))["status"], "pass");
    }
}
