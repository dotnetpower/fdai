//! SRP submodule `part2_settings_diagnostics_db` split from `settings`.

#[allow(unused_imports)]
use super::*;

/// Names what the audit probe verified. Only a probe that followed hash links may say so; an older
/// core counted rows, which proves that the table is readable and nothing about its integrity.
fn audit_probe_text(probe: Option<&Value>, status_ko: &str) -> (String, String) {
    let links = probe.is_some_and(|p| p.get("check").and_then(Value::as_str) == Some("hash_links"));
    if !links {
        return (String::from("audit table read"), format!("운영 이력 표 읽기 {status_ko}"));
    }
    let checked = probe
        .and_then(|p| p.get("records_checked"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    (
        format!("hash links of the latest {checked} audit records"),
        format!("최근 운영 이력 {checked}건의 해시 연결 {status_ko}"),
    )
}

pub async fn fetch_settings_diagnostics_db(db: &DbHandle) -> Option<Value> {
    let started = std::time::Instant::now();
    let pg_sql = "SELECT pg_size_pretty(pg_database_size(current_database())), \
                  (SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()), \
                  current_setting('max_connections'), \
                  (SELECT count(*) FROM audit_log), \
                  (SELECT count(*) FROM llm_invocation), \
                  (SELECT count(*) FROM operational_retention_policy), \
                  (SELECT count(*) FROM state_kv)";

    let (Ok(pg_res), Ok(readiness), Ok(mcp_res)) = tokio::join!(
        db.query_single_readonly(pg_sql),
        fetch_kv_exact(db, "runtime:startup-readiness:latest"),
        db.query_single_readonly("SELECT coalesce(max(revision), 0) FROM mcp_catalog_state"),
    ) else {
        return None;
    };

    let db_latency_ms = started.elapsed().as_millis() as u64;
    let row = pg_res.rows.first()?;
    let db_size = cell_str(row, 0);
    let active_conns = cell_i64(row, 1).unwrap_or(0);
    let max_conns = cell_str(row, 2);
    let audit_count = cell_i64(row, 3).unwrap_or(0);
    let llm_count = cell_i64(row, 4).unwrap_or(0);
    let retention_count = cell_i64(row, 5).unwrap_or(0);
    let state_kv_count = cell_i64(row, 6).unwrap_or(0);
    let mcp_rev = mcp_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);

    let probes: Vec<Value> = readiness
        .as_ref()
        .and_then(|(v, _)| v.get("results"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    let find_probe = |id: &str| -> Option<&Value> {
        probes
            .iter()
            .find(|p| p.get("probe_id").and_then(Value::as_str) == Some(id))
    };

    let events_probe = find_probe("agent-events.store");
    let catalog_probe = find_probe("catalog.load");
    let identity_probe = find_probe("identity.token");
    let audit_chain_probe = find_probe("audit.chain");

    let status_ko = |st: &str| -> &'static str {
        match st {
            "passed" => "정상 통과",
            "failed" => "점검 실패",
            "not-measured" => "미측정",
            _ => "확인 필요",
        }
    };

    let db_endpoint = db
        .redacted_endpoint()
        .unwrap_or_else(|| String::from("configured-postgres"));

    let components = vec![
        json!({
            "id": "postgres",
            "name": "PostgreSQL 상태 저장소",
            "measurement_status": "measured",
            "measurement_state": "measured",
            "status": "healthy",
            "detail": format!("Live connected · DB latency {db_latency_ms}ms · {db_size} · conns {active_conns}/{max_conns}"),
                "detail_ko": format!("실시간 연결됨 · DB 응답 {db_latency_ms}ms · {db_size} · 연결 {active_conns}/{max_conns}"),
            "tech": {
                "endpoint": db_endpoint,
                "database_size": db_size,
                "db_latency_ms": db_latency_ms,
                "connections": format!("{active_conns}/{max_conns}"),
                "audit_log_count": audit_count,
                "llm_invocation_count": llm_count,
                "retention_policy_count": retention_count
            }
        }),
        match events_probe {
            Some(p) => {
                let st = p.get("status").and_then(Value::as_str).unwrap_or("unknown");
                let ms = p
                    .get("latency_ms")
                    .and_then(Value::as_f64)
                    .map(|v| format!("{v:.1} ms"))
                    .unwrap_or_else(|| "—".to_string());
                let (name, check, check_ko) =
                    ("에이전트 이벤트 저장소", "Event log read and write", "이벤트 읽기와 쓰기");
                json!({
                    "id": "event-bus",
                    "name": name,
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "status": if st == "passed" { "healthy" } else { "degraded" },
                    "detail": format!("{check} {st} · latency {ms}"),
                    "detail_ko": format!("{check_ko} {} · 응답 {ms}", status_ko(st)),
                    "tech": {
                        "probe_id": "agent-events.store",
                        "probe_status": st,
                        "latency_ms": ms
                    }
                })
            }
            None => json!({
                "id": "event-bus",
                "name": "에이전트 이벤트 저장소",
                "measurement_status": "not-measured",
                "measurement_state": "not-measured",
                "status": "not-measured",
                "detail": "No recent startup check recorded",
                "detail_ko": "최근 기동 점검 기록 없음",
                "tech": { "probe_id": "agent-events.store", "probe_status": "not-measured" }
            }),
        },
        match catalog_probe {
            Some(p) => {
                let st = p.get("status").and_then(Value::as_str).unwrap_or("unknown");
                json!({
                    "id": "ontology-cache",
                    "name": "보존 정책 · MCP 카탈로그 표",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "status": if st == "passed" { "healthy" } else { "degraded" },
                    "detail": format!("Table read {st} · {retention_count} retention policies"),
                    "detail_ko": format!("표 읽기 {} · 보존 정책 {retention_count}건", status_ko(st)),
                    "tech": {
                        "probe_id": "catalog.load",
                        "probe_status": st,
                        "mcp_revision": mcp_rev,
                        "retention_policy_count": retention_count
                    }
                })
            }
            None => json!({
                "id": "ontology-cache",
                "name": "보존 정책 · MCP 카탈로그 표",
                "measurement_status": "not-measured",
                "measurement_state": "not-measured",
                "status": "not-measured",
                "detail": "No recent catalog load check recorded",
                "detail_ko": "최근 카탈로그 로드 점검 기록 없음",
                "tech": { "probe_id": "catalog.load", "probe_status": "not-measured" }
            }),
        },
        match identity_probe {
            Some(p) => {
                let st = p.get("status").and_then(Value::as_str).unwrap_or("unknown");
                let audit_st = audit_chain_probe
                    .and_then(|a| a.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("not-measured");
                let (audit_en, audit_ko) = audit_probe_text(audit_chain_probe, status_ko(audit_st));
                json!({
                    "id": "identity-keyvault",
                    "name": "로그인 인증 설정 · 운영 이력",
                    "measurement_status": "measured",
                    "measurement_state": "measured",
                    "status": if st == "passed" && audit_st != "failed" { "healthy" } else { "degraded" },
                    "detail": format!("Auth configuration {st} · {audit_en} {audit_st} · {llm_count} AI calls"),
                    "detail_ko": format!("인증 설정 {} · {audit_ko} · AI 호출 {llm_count}건", status_ko(st)),
                    "tech": {
                        "identity_probe": "identity.token",
                        "identity_status": st,
                        "audit_chain_probe": "audit.chain",
                        "audit_chain_status": audit_st,
                        "llm_invocation_count": llm_count
                    }
                })
            }
            None => json!({
                "id": "identity-keyvault",
                "name": "로그인 인증 설정 · 운영 이력",
                "measurement_status": "not-measured",
                "measurement_state": "not-measured",
                "status": "not-measured",
                "detail": "No recent auth token check recorded",
                "detail_ko": "최근 인증 토큰 점검 기록 없음",
                "tech": { "identity_probe": "identity.token", "identity_status": "not-measured" }
            }),
        },
    ];

    Some(json!({
        "measurement_status": "measured",
        "measurement_state": "measured",
        "source": "postgres-direct",
        "db_latency_ms": db_latency_ms,
        "postgres": {
            "database_size": db_size,
            "db_latency_ms": db_latency_ms,
            "active_connections": active_conns,
            "max_connections": max_conns,
            "audit_log_count": audit_count,
            "llm_invocation_count": llm_count,
            "retention_policy_count": retention_count,
            "state_kv_count": state_kv_count,
            "mcp_revision": mcp_rev
        },
        "startup_readiness_updated_at": readiness.as_ref().map(|(_, ts)| ts.clone()).unwrap_or_default(),
        "startup_readiness_probe_count": probes.len(),
        "components": components,
        "optional_runtime_profile": {
            "measurement_status": "not-measured",
            "measurement_state": "not-measured",
            "reason": "on_demand_only_never_fabricated_as_zero"
        }
    }))
}

/// Days left of a period that started at `created_at`. An expired note stays visible with 0 days.
fn days_left(total: Option<i64>, created_at: &str, now_epoch_secs: i64) -> Option<i64> {
    let elapsed = crate::repos::operations::parse_utc_iso_epoch_secs(created_at)
        .map_or(0, |start| (now_epoch_secs - start).max(0) / 86400);
    total.map(|days| (days - elapsed).max(0))
}

/// `fact_owner` limits personal memory facts to that person. `None` is a local console, where one
/// person owns everything.
pub async fn fetch_settings_memory(
    db: &DbHandle,
    fact_owner: Option<&str>,
    scope_filter: &str,
    search_q: &str,
) -> Option<Value> {
    let op_mem_sql = "SELECT id::text, scope_kind, scope_ref, category, body, \
                      coalesce(ttl_seconds, 0), \
                      to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                      FROM operator_memory WHERE superseded_by IS NULL \
                      ORDER BY created_at DESC LIMIT 60";
    let owner = fact_owner.map_or_else(|| String::from("NULL"), pg_quote_literal);
    let user_fact_sql = format!("SELECT memory_id, category, body, \
                         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                         coalesce(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
                         CASE WHEN expires_at IS NOT NULL THEN GREATEST(0, CEIL(EXTRACT(EPOCH FROM (expires_at - now())) / 86400.0))::bigint ELSE NULL END \
                         FROM user_memory_fact WHERE superseded_by IS NULL \
                         AND principal_id = COALESCE({owner}, principal_id) \
                         ORDER BY created_at DESC LIMIT 60");
    let comp_sql = "SELECT candidate_id, scope_kind, scope_ref, category, state, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM memory_compaction_candidate \
                    ORDER BY created_at DESC LIMIT 20";
    let onto_scopes_sql = "SELECT id, object_type, revision, \
                           to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                           FROM ontology_resource WHERE object_type = 'Resource' \
                           ORDER BY updated_at DESC, id ASC LIMIT 8";
    let onto_cnt_sql = "SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource'";

    let scopes_sql = "SELECT DISTINCT substring(id FROM '(?i)/(?:resource-group|resourcegroups)/([^/]+)') AS rg \
                      FROM ontology_resource \
                      WHERE id ~* '/(resource-group|resourcegroups)/' \
                      ORDER BY rg ASC LIMIT 100";
    let (
        Ok(retention),
        Ok(op_res),
        Ok(user_res),
        Ok(comp_res),
        Ok(onto_res),
        Ok(onto_cnt_res),
        Ok(actions_kv),
        Ok(console_mem_kv),
        scopes_res,
    ) = tokio::join!(
        fetch_retention_policies(db),
        db.query_single_readonly(op_mem_sql),
        db.query_single_readonly(&user_fact_sql),
        db.query_single_readonly(comp_sql),
        db.query_single_readonly(onto_scopes_sql),
        db.query_single_readonly(onto_cnt_sql),
        fetch_kv_prefix_list(db, "settings:memory:action:", 500),
        fetch_kv_prefix_list(db, "settings:memory:item:", 500),
        db.query_single_readonly(scopes_sql),
    )
    else {
        return None;
    };
    let available_scopes = build_available_scopes(scopes_res.ok().as_ref());

    let mut deleted_memory_ids: HashSet<String> = HashSet::new();
    let mut extended_memory_days: HashMap<String, i64> = HashMap::new();
    for (_k, v, _ts) in &actions_kv {
        let Some(mem_id) = v
            .get("memory_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        match v.get("action").and_then(Value::as_str) {
            Some("delete") if v.get("confirmed").and_then(Value::as_bool) == Some(true) => {
                deleted_memory_ids.insert(mem_id.to_string());
            }
            Some("extend") => {
                if let Some(days) = v.get("extend_days").and_then(Value::as_i64) {
                    if days > 0 {
                        extended_memory_days
                            .entry(mem_id.to_string())
                            .or_insert(days);
                    }
                }
            }
            _ => {}
        }
    }

    let search_lower = search_q.to_ascii_lowercase();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));
    let mut items: Vec<Value> = Vec::new();

    for r in &op_res.rows {
        let mem_id = cell_str(r, 0);
        if deleted_memory_ids.contains(&mem_id) {
            continue;
        }
        let scope_kind = cell_str(r, 1);
        let ttl_sec = cell_i64(r, 5).unwrap_or(0);
        let base_expires_days: Option<i64> = if ttl_sec > 0 {
            Some((ttl_sec / 86400).max(1))
        } else {
            None
        };
        let expires_days: Option<i64> = match (
            base_expires_days,
            extended_memory_days.get(&mem_id).copied(),
        ) {
            (Some(base), Some(extra)) => Some(base + extra),
            (None, Some(extra)) => Some(extra),
            (base, None) => base,
        };
        let expires_days = days_left(expires_days, &cell_str(r, 6), now);
        let item = json!({
            "memory_id": mem_id,
            "scope": scope_kind,
            "scope_ref": cell_str(r, 2),
            "category": cell_str(r, 3),
            "body": cell_str(r, 4),
            "expires_days": expires_days,
            "created_at": cell_str(r, 6),
            "source_table": "operator_memory"
        });
        let scope_ok = scope_filter == "all" || scope_kind.eq_ignore_ascii_case(scope_filter);
        let text_ok = search_lower.is_empty()
            || item
                .to_string()
                .to_ascii_lowercase()
                .contains(&search_lower);
        if scope_ok && text_ok {
            items.push(item);
        }
    }

    for r in &user_res.rows {
        let mem_id = cell_str(r, 0);
        if deleted_memory_ids.contains(&mem_id) {
            continue;
        }
        let base_expires_days = cell_i64(r, 5);
        let expires_days: Option<i64> = match (
            base_expires_days,
            extended_memory_days.get(&mem_id).copied(),
        ) {
            (Some(base), Some(extra)) => Some(base + extra),
            (None, Some(extra)) => Some(extra),
            (base, None) => base,
        };
        let item = json!({
            "memory_id": mem_id,
            "scope": "resource",
            "scope_ref": cell_str(r, 1),
            "category": cell_str(r, 1),
            "body": cell_str(r, 2),
            "expires_days": expires_days,
            "created_at": cell_str(r, 3),
            "expires_at": cell_str(r, 4),
            "source_table": "user_memory_fact"
        });
        let scope_ok = scope_filter == "all" || scope_filter == "resource";
        let text_ok = search_lower.is_empty()
            || item
                .to_string()
                .to_ascii_lowercase()
                .contains(&search_lower);
        if scope_ok && text_ok {
            items.push(item);
        }
    }

    for (k, v, ts) in console_mem_kv {
        let mem_id = v
            .get("memory_id")
            .and_then(Value::as_str)
            .unwrap_or(k.strip_prefix("settings:memory:item:").unwrap_or(&k))
            .to_string();
        if deleted_memory_ids.contains(&mem_id) {
            continue;
        }
        let scope_kind = v
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("subscription");
        let base_days = v.get("expires_days").and_then(Value::as_i64).or(Some(30));
        let expires_days = match (base_days, extended_memory_days.get(&mem_id).copied()) {
            (Some(b), Some(e)) => Some(b + e),
            (None, Some(e)) => Some(e),
            (b, None) => b,
        };
        let expires_days = days_left(expires_days, &ts, now);
        let item = json!({
            "memory_id": mem_id,
            "scope": scope_kind,
            "scope_ref": v.get("scope_ref").and_then(Value::as_str).unwrap_or("subscription"),
            "category": v.get("category").and_then(Value::as_str).unwrap_or("operator_note"),
            "body": v.get("body").and_then(Value::as_str).unwrap_or(""),
            "expires_days": expires_days,
            "created_at": ts,
            "source_table": "state_kv"
        });
        let scope_ok = scope_filter == "all" || scope_kind.eq_ignore_ascii_case(scope_filter);
        let text_ok = search_lower.is_empty()
            || item
                .to_string()
                .to_ascii_lowercase()
                .contains(&search_lower);
        if scope_ok && text_ok {
            items.push(item);
        }
    }

    let compactions: Vec<Value> = comp_res
        .rows
        .iter()
        .map(|r| {
            json!({
                "candidate_id": cell_str(r, 0),
                "scope": cell_str(r, 1),
                "scope_ref": cell_str(r, 2),
                "category": cell_str(r, 3),
                "state": cell_str(r, 4),
                "created_at": cell_str(r, 5)
            })
        })
        .collect();

    let recent_actions: Vec<Value> = actions_kv
        .into_iter()
        .map(|(k, v, ts)| json!({ "key": k, "action": v, "recorded_at": ts }))
        .collect();

    let observed_ontology_scopes: Vec<Value> = onto_res
        .rows
        .iter()
        .map(|r| {
            let full_id = cell_str(r, 0);
            let (rg, name) = short_ontology_label(&full_id);
            json!({
                "resource_id": full_id,
                "resource_group": rg,
                "resource_name": name,
                "object_type": cell_str(r, 1),
                "revision": cell_i64(r, 2).unwrap_or(0),
                "updated_at": cell_str(r, 3)
            })
        })
        .collect();
    let ontology_resources_count = onto_cnt_res
        .rows
        .first()
        .and_then(|r| cell_i64(r, 0))
        .unwrap_or(0);

    Some(json!({
        "items": items,
        "count": items.len(),
        "operator_memory_count": op_res.rows.len(),
        "user_memory_fact_count": user_res.rows.len(),
        "retention_policies": retention,
        "retention_policy_count": retention.len(),
        "compactions": compactions,
        "compaction_count": compactions.len(),
        "observed_ontology_scopes": observed_ontology_scopes,
        "ontology_resources_count": ontology_resources_count,
        "available_scopes": available_scopes,
        "recent_actions": recent_actions
    }))
}

#[cfg(test)]
mod probe_text_tests {
    use super::*;

    #[test]
    fn a_note_counts_its_days_down_and_never_below_zero() {
        let start = "2026-12-01T00:00:00Z";
        let at = |days: i64| {
            crate::repos::operations::parse_utc_iso_epoch_secs(start).expect("time") + days * 86400
        };
        assert_eq!(super::days_left(Some(30), start, at(0)), Some(30));
        assert_eq!(super::days_left(Some(30), start, at(12)), Some(18));
        assert_eq!(super::days_left(Some(30), start, at(45)), Some(0));
        assert_eq!(super::days_left(None, start, at(45)), None);
    }

    #[test]
    fn audit_text_claims_links_only_when_the_probe_followed_them() {
        let old = json!({ "probe_id": "audit.chain", "status": "passed" });
        assert_eq!(audit_probe_text(Some(&old), "정상 통과").1, "운영 이력 표 읽기 정상 통과");
        let new = json!({ "status": "passed", "check": "hash_links", "records_checked": 200 });
        assert_eq!(audit_probe_text(Some(&new), "정상 통과").1, "최근 운영 이력 200건의 해시 연결 정상 통과");
    }
}
