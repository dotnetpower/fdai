//! Live PostgreSQL `operator_incident_projection` query implementation for `LiveInfraHandle`.

use super::*;

impl LiveInfraHandle {
    pub async fn query_incidents(&self, _query_str: &str, now_iso: &str) -> Option<Value> {
        // Records of violated rules (`inc-corr-`) are findings unless a person worked on them.
        let sql = concat!("SELECT correlation_id, last_seq, ", crate::incident_state_sql!(), ", projected_vertical, projected_severity, group_history_count, COALESCE(canonical_incident_id, ''), COALESCE(canonical_incident_number, ''), COALESCE(canonical_ticket_id, ''), COALESCE(canonical_opened_at, ''), history::text FROM operator_incident_projection WHERE valid_to_seq IS NULL AND has_canonical_incident AND (correlation_id NOT LIKE 'inc-corr-%' OR EXISTS (SELECT 1 FROM state_kv w WHERE w.key LIKE 'console\\_v1:operations:intervention:%' AND w.value->>'correlation_id' IN (correlation_id, canonical_incident_id, canonical_incident_number))) ORDER BY last_seq DESC LIMIT 100");
        let res = self.pg_query(sql, now_iso).await?;
        let mut items: Vec<Value> = Vec::with_capacity(res.rows.len());
        let mut max_seq: u64 = 0;
        let mut agent_mitigated_refs: Vec<String> = Vec::new();
        let mut pending_refs: Vec<String> = Vec::new();
        let mut seen_corr = std::collections::BTreeSet::new();

        for row in &res.rows {
            let corr = cell_str(row, 0).trim().to_string();
            if corr.is_empty() || !seen_corr.insert(corr.clone()) {
                continue;
            }
            let seq = cell_u64(row, 1);
            max_seq = max_seq.max(seq);
            let raw_state = cell_str(row, 2).trim();
            let status = match raw_state {
                "open" => "open",
                "resolved" | "closed" | "mitigated" => "resolved",
                _ => "in_progress",
            };
            let lifecycle_state = match raw_state {
                "open" => "open",
                "resolved" => "resolved",
                "closed" => "closed",
                "mitigated" => "mitigated",
                _ => "triaging",
            };
            let vertical = non_empty_or(cell_str(row, 3), "operations");
            let severity = non_empty_or(cell_str(row, 4), "medium");
            let history_count = cell_u64(row, 5).max(1);
            let inc_id = opt_non_empty(cell_str(row, 6));
            let inc_num = opt_non_empty(cell_str(row, 7));
            let ticket_id = opt_non_empty(cell_str(row, 8));
            let opened_at =
                opt_non_empty(cell_str(row, 9)).unwrap_or_else(|| now_iso.to_string());
            let hist_val = serde_json::from_str::<Value>(cell_str(row, 10)).ok();

            let mut title = inc_num.clone().unwrap_or_else(|| corr.clone());
            let mut summary: Option<String> = None;
            let mut target_ref: Option<String> = None;
            let mut subscription: Option<String> = None;
            let mut rule_id: Option<String> = None;
            let mut latest_mode = "shadow";
            let mut disposition = status.to_string();
            let mut agents: Vec<String> = Vec::new();
            if let Some(arr) = hist_val.as_ref().and_then(Value::as_array) {
                for ev in arr {
                    if let Some(actor) = ev.get("actor").and_then(Value::as_str) {
                        if !actor.is_empty() && !agents.iter().any(|a| a == actor) {
                            agents.push(actor.to_string());
                        }
                    }
                    if let Some(m) = ev.get("mode").and_then(Value::as_str) {
                        latest_mode = normalize_mode(m);
                    }
                    if let Some(entry) = ev.get("entry").and_then(Value::as_object) {
                        if let Some(t) = entry.get("title").and_then(Value::as_str) {
                            if !t.trim().is_empty() {
                                title = t.trim().to_string();
                            }
                        }
                        if let Some(s) = entry.get("summary").and_then(Value::as_str) {
                            if !s.trim().is_empty() {
                                summary = Some(s.trim().to_string());
                            }
                        }
                        if let Some(r) = entry
                            .get("target_ref")
                            .or_else(|| entry.get("resource_id"))
                            .or_else(|| entry.get("resource_ref"))
                            .and_then(Value::as_str)
                        {
                            if !r.trim().is_empty() {
                                target_ref = Some(r.trim().to_string());
                            }
                        }
                        if let Some(sub) = entry.get("subscription").and_then(Value::as_str) {
                            if !sub.trim().is_empty() {
                                subscription = Some(sub.trim().to_string());
                            }
                        }
                        if let Some(rid) = entry.get("rule_id").and_then(Value::as_str) {
                            if !rid.trim().is_empty() {
                                rule_id = Some(rid.trim().to_string());
                            }
                        }
                        if let Some(o) = entry.get("outcome").and_then(Value::as_str) {
                            if !o.trim().is_empty() {
                                disposition = o.trim().to_string();
                            }
                        }
                    }
                }
            }

            if status == "resolved" {
                agent_mitigated_refs.push(corr.clone());
            } else {
                pending_refs.push(corr.clone());
            }

            items.push(json!({
                "correlation_id": corr,
                "incident_id": inc_id,
                "incident_number": inc_num,
                "ticket_id": ticket_id,
                "title": title,
                "summary": summary,
                "title_source": "recorded_title",
                "title_presentation": null,
                "source": null,
                "response_plan": null,
                "severity": severity,
                "status": status,
                "status_source": "incident_lifecycle",
                "lifecycle_state": lifecycle_state,
                "target_ref": target_ref,
                "resource": target_ref,
                "subscription": subscription,
                "rule_id": rule_id,
                "disposition": disposition,
                "verdict": status,
                "vertical": vertical,
                "opened_at": opened_at,
                "last_updated_at": opened_at,
                "latest_mode": latest_mode,
                "history_count": history_count,
                "involved_agents": agents
            }));
        }

        let denominator = agent_mitigated_refs.len() + pending_refs.len();
        Some(json!({
            "items": items,
            "next_cursor": null,
            "metrics": {
                "source": "postgres-live",
                "snapshot_seq": max_seq,
                "denominator": denominator,
                "matched_total": denominator,
                "truncated": false,
                "window_from": null,
                "window_to": null,
                "cohorts": {
                    "agent_mitigated": agent_mitigated_refs.len(),
                    "agent_assisted": 0,
                    "human_mitigated": 0,
                    "pending": pending_refs.len(),
                    "integrity_excluded": 0
                },
                "drilldown": {
                    "agent_mitigated": agent_mitigated_refs,
                    "agent_assisted": [],
                    "human_mitigated": [],
                    "pending": pending_refs,
                    "integrity_excluded": []
                },
                "drilldown_truncated": {
                    "agent_mitigated": false,
                    "agent_assisted": false,
                    "human_mitigated": false,
                    "pending": false,
                    "integrity_excluded": false
                },
                "median_time_to_mitigate_seconds": null,
                "time_to_mitigate_sample_size": 0,
                "terminal_rule": "resolved_and_independently_verified"
            }
        }))
    }

    pub async fn query_incident_attention_items(&self, now_iso: &str) -> Vec<Value> {
        let Some(page) = self.query_incidents("", now_iso).await else {
            return Vec::new();
        };
        page.get("items")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}
