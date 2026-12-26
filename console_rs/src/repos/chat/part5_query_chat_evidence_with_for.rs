//! SRP submodule `part5_query_chat_evidence_with_for` split from `chat`.

#[allow(unused_imports)]
use super::*;

pub async fn query_chat_evidence_with_form(
    db: &DbHandle,
    prompt: &str,
    selected_node: &str,
    semantic_form: Option<&SemanticQuestionForm>,
) -> Option<ChatDbEvidence> {
    let prompt_lc_plan = prompt.to_ascii_lowercase();
    let rg_prompt = is_resource_group_prompt(prompt);
    let inv_prompt = is_inventory_summary_prompt(prompt);
    let state_prompt = is_resource_state_prompt(prompt);
    let change_prompt = is_change_or_freshness_prompt(prompt);
    let rag_prompt = is_governance_rag_prompt(prompt);
    let rule_prompt = is_rule_prompt(prompt);
    let sec_prompt = is_security_prompt(prompt);
    let code_sec_prompt = is_code_security_evidence_prompt(prompt);
    let iam_prompt = is_iam_identity_prompt(prompt)
        || semantic_form.is_some_and(|f| {
            f.requested_concepts.iter().any(|c| {
                let lc = c.to_ascii_lowercase();
                lc.contains("user account")
                    || lc.contains("user_account")
                    || lc.contains("role-assignment")
                    || lc.contains("role_assignment")
                    || lc.contains("role assignment")
                    || lc.contains("rbac")
                    || lc.contains("principal")
                    || lc.contains("entra")
                    || lc.contains("directory user")
                    || lc == "iam"
                    || lc == "user"
                    || lc == "users"
            })
        });
    let hil_prompt = prompt.contains("승인 대기")
        || prompt.contains("승인대기")
        || prompt.contains("안전장치")
        || prompt_lc_plan.contains("/approvals")
        || prompt_lc_plan.contains("pending approval")
        || prompt_lc_plan.contains("pending hil")
        || prompt_lc_plan.contains("human-in-the-loop")
        || prompt_lc_plan
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == "hil");
    let cost_prompt = prompt.contains("비용")
        || prompt.contains("과금")
        || prompt.contains("요금")
        || prompt.contains("예산")
        || prompt.contains("청구")
        || prompt_lc_plan.contains("cost")
        || prompt_lc_plan.contains("billing")
        || prompt_lc_plan.contains("budget")
        || prompt_lc_plan.contains("invoice")
        || prompt_lc_plan.contains("spend")
        || prompt_lc_plan.contains("finops")
        || prompt_lc_plan.contains("focus");
    let telemetry_prompt = prompt.contains("미수집")
        || prompt.contains("실시간")
        || prompt.contains("대역폭")
        || prompt.contains("커넥션 풀")
        || prompt.contains("이그레스")
        || prompt.contains("가용률")
        || prompt.contains("에러율")
        || prompt.contains("복제 지연")
        || prompt.contains("사용률")
        || prompt.contains("저장 용량")
        || prompt.contains("데이터 용량")
        || prompt.contains("잔여 용량")
        || prompt.contains("패킷 드롭")
        || prompt.contains("스로틀링")
        || prompt.contains("타임아웃")
        || prompt.contains("왕복 지연")
        || prompt.contains("오토스케일")
        || prompt_lc_plan.contains("egress")
        || prompt_lc_plan.contains("latency")
        || prompt_lc_plan.contains("p99")
        || prompt_lc_plan.contains("p50")
        || prompt_lc_plan.contains("response time")
        || prompt_lc_plan.contains("sla")
        || prompt_lc_plan.contains("5xx")
        || prompt_lc_plan.contains("vram")
        || prompt_lc_plan.contains("free disk")
        || prompt_lc_plan.contains("disk space")
        || prompt_lc_plan.contains("packet drop")
        || prompt_lc_plan.contains("retransmission")
        || prompt_lc_plan.contains("query execution duration")
        || prompt_lc_plan.contains("query duration")
        || prompt_lc_plan.contains("container restarts")
        || prompt_lc_plan.contains("pod restart")
        || prompt_lc_plan.contains("timeout")
        || prompt_lc_plan.contains("requests per second")
        || prompt_lc_plan.contains("pull latency")
        || prompt_lc_plan.contains("throttl")
        || prompt_lc_plan
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| matches!(w, "rps" | "rtt" | "tps"))
        || prompt_lc_plan.contains("memory utilization")
        || prompt_lc_plan.contains("cpu utilization")
        || prompt_lc_plan.contains("replication lag")
        || prompt_lc_plan.contains("iops")
        || prompt_lc_plan.contains("mbps")
        || prompt_lc_plan.contains("gbps")
        || prompt_lc_plan.contains("bandwidth")
        || prompt_lc_plan.contains("qps")
        || prompt_lc_plan.contains("oomkill")
        || prompt_lc_plan.contains("connection count");
    let _ = telemetry_prompt;
    let non_azure_cloud_prompt = (prompt_lc_plan.contains("aws ")
        || prompt_lc_plan.contains("gcp ")
        || prompt_lc_plan.contains("cloudwatch")
        || prompt_lc_plan.contains("bigquery"))
        && (prompt_lc_plan.contains("lambda")
            || prompt_lc_plan.contains("ec2")
            || prompt_lc_plan.contains("eks")
            || prompt_lc_plan.contains("rds")
            || prompt_lc_plan.contains("s3")
            || prompt_lc_plan.contains("sqs")
            || prompt_lc_plan.contains("route53")
            || prompt_lc_plan.contains("kinesis")
            || prompt_lc_plan.contains("cloudfront")
            || prompt_lc_plan.contains("dynamodb")
            || prompt_lc_plan.contains("gke")
            || prompt_lc_plan.contains("cloud run")
            || prompt_lc_plan.contains("cloud sql")
            || prompt_lc_plan.contains("cloud functions")
            || prompt_lc_plan.contains("pub/sub")
            || prompt_lc_plan.contains("pubsub")
            || prompt_lc_plan.contains("spanner")
            || prompt_lc_plan.contains("dataflow")
            || prompt_lc_plan.contains("cloud armor")
            || prompt_lc_plan.contains("cloudwatch")
            || prompt_lc_plan.contains("bigquery"));
    let audit_prompt = prompt.contains("감사")
        || prompt.contains("운영 이력")
        || prompt.contains("시퀀스")
        || prompt_lc_plan.contains("audit")
        || prompt_lc_plan.contains("sequence")
        || prompt_lc_plan.contains("/trace");
    let incident_prompt = prompt.contains("인시던트")
        || prompt.contains("장애")
        || prompt_lc_plan.contains("incident")
        || prompt_lc_plan.contains("inc-")
        || prompt_lc_plan.contains("/risks")
        || prompt_lc_plan.contains("/incidents");
    let topology_prompt = [
        "관계",
        "계통",
        "연결",
        "토폴로지",
        "그래프",
        "의존",
        "종속",
        "영향 범위",
        "피어링",
        "네트워크 토폴로지",
        "네트워크 구조",
        "네트워크 영향",
        "서브넷",
        "고립",
        "단절",
        "원인 분석",
    ]
    .iter()
    .any(|k| prompt.contains(k))
        || [
            "topology",
            "graph",
            "lineage",
            "relationship",
            "dependenc",
            "connected",
            "isolated",
            "broken link",
            "blast radius",
            "peering",
            "vnet",
            "subnet",
            "cidr",
            "/ontology",
        ]
        .iter()
        .any(|k| prompt_lc_plan.contains(k));
    let has_specific_form_target = semantic_form.is_some_and(|f| {
        !f.target_resource_groups.is_empty()
            || f.target_name_fragments.iter().any(|frag| {
                let fl = frag.trim().to_ascii_lowercase();
                !fl.is_empty()
                    && !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(&fl)
                    && !matches!(
                        fl.as_str(),
                        "critical" | "high" | "medium" | "low" | "open" | "resolved" | "all"
                    )
            })
    });
    let has_resource_target_companion = has_specific_form_target
        || semantic_form
            .is_some_and(|f| !f.matched_catalog_types.is_empty() || !f.target_locations.is_empty())
        || topology_prompt
        || rg_prompt
        || state_prompt
        || inv_prompt;
    let clean_meta_prompt = is_clean_conversational_or_meta_prompt(prompt);
    let non_resource_ledger_only = !has_resource_target_companion
        && (cost_prompt
            || non_azure_cloud_prompt
            || iam_prompt
            || clean_meta_prompt
            || incident_prompt
            || hil_prompt
            || rule_prompt
            || audit_prompt
            || (code_sec_prompt && !change_prompt));
    let mut keywords = extract_query_keywords(prompt, selected_node);
    if let Some(form) = semantic_form {
        for tok in form
            .requested_concepts
            .iter()
            .chain(form.matched_catalog_types.iter())
            .chain(form.target_name_fragments.iter())
        {
            let low = tok.trim().to_ascii_lowercase();
            let is_non_res =
                fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(&low);
            if low.len() >= 2
                && !is_non_res
                && !keywords.iter().any(|k| k == &low)
                && keywords.len() < 8
            {
                keywords.push(low);
            }
        }
    }

    let form_verified_absence = semantic_form.is_some_and(|f| {
        f.absent_catalog_types
            .iter()
            .any(|t| !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t))
            && f.matched_catalog_types.is_empty()
            && f.target_name_fragments.is_empty()
            && f.target_resource_groups.is_empty()
            && !f.needs_inference
            && !f.needs_forecast
    });
    let deep_ontology_mode = semantic_form.is_some_and(|f| f.needs_inference || f.needs_forecast);

    // Stage 1: Snapshot, resource-group/type/state/freshness inventory & precision resource/incident lookup
    let t1 = Instant::now();
    let res_where = if form_verified_absence || non_resource_ledger_only {
        // Guaranteed 0 unrelated ontology_resource rows for absent concepts or dedicated non-resource ledgers
        // (HIL state_kv, FinOps cost, audit_log, rules, code_security).
        String::from("WHERE 1 = 0")
    } else if iam_prompt && !topology_prompt && !rg_prompt && !state_prompt {
        // Scope IAM user-account queries strictly to User role assignments rather than random ServicePrincipal GUIDs.
        String::from(
            "WHERE object_type = 'Resource' \
             AND COALESCE(properties->>'type', '') = 'authorization.role-assignment' \
             AND lower(COALESCE(properties->'properties'->'properties'->>'principalType', '')) = 'user'",
        )
    } else if let Some(form) = semantic_form.filter(|f| {
        !f.matched_catalog_types.is_empty()
            || !f.target_resource_groups.is_empty()
            || !f.target_locations.is_empty()
            || !f.target_name_fragments.is_empty()
    }) {
        let mut clauses: Vec<String> = vec![String::from("object_type = 'Resource'")];
        if !form.matched_catalog_types.is_empty() {
            let quoted: Vec<String> = form
                .matched_catalog_types
                .iter()
                .map(|t| pg_quote_literal(t))
                .collect();
            clauses.push(format!(
                "COALESCE(properties->>'type', '') IN ({})",
                quoted.join(", ")
            ));
        }
        if !form.target_resource_groups.is_empty() {
            let rg_conds: Vec<String> = form
                .target_resource_groups
                .iter()
                .map(|rg| {
                    format!(
                        "lower(split_part(id, '/', 3)) = lower({})",
                        pg_quote_literal(rg)
                    )
                })
                .collect();
            clauses.push(format!("({})", rg_conds.join(" OR ")));
        }
        if !form.target_locations.is_empty() {
            let loc_conds: Vec<String> = form
                .target_locations
                .iter()
                .map(|loc| {
                    format!(
                        "lower(COALESCE(properties->>'location', '')) = lower({})",
                        pg_quote_literal(loc)
                    )
                })
                .collect();
            clauses.push(format!("({})", loc_conds.join(" OR ")));
        }
        if !form.target_name_fragments.is_empty() {
            let frag_conds: Vec<String> = form
                .target_name_fragments
                .iter()
                .map(|frag| {
                    let pat = quote_like_contains(frag);
                    format!(
                        "(id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\')"
                    )
                })
                .collect();
            clauses.push(format!("({})", frag_conds.join(" OR ")));
        }
        format!("WHERE {}", clauses.join(" AND "))
    } else if keywords.is_empty() {
        String::from("WHERE object_type = 'Resource'")
    } else {
        let conds: Vec<String> = keywords
            .iter()
            .take(4)
            .map(|kw| {
                let pat = quote_like_contains(kw);
                format!(
                    "(id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' \
                     OR COALESCE(properties->>'type', '') ILIKE {pat} ESCAPE '\\')"
                )
            })
            .collect();
        // Restrict keyword search to real cloud `Resource` instances (never leak `FrameworkControl` or
        // `BenchmarkValidation` English prose such as ExpressRoute "Admin State" into resource matches).
        format!(
            "WHERE object_type = 'Resource' AND ({})",
            conds.join(" OR ")
        )
    };
    let primary_rank_sql = if let Some(first_kw) = keywords.first() {
        let pat = quote_like_contains(first_kw);
        format!(
            "(CASE WHEN id ILIKE {pat} ESCAPE '\\' OR COALESCE(properties->>'name', '') ILIKE {pat} ESCAPE '\\' \
                   OR COALESCE(properties->>'title', '') ILIKE {pat} ESCAPE '\\' THEN 0 \
                   WHEN object_type = 'Resource' THEN 1 ELSE 2 END)"
        )
    } else {
        String::from("(CASE WHEN object_type = 'Resource' THEN 0 ELSE 1 END)")
    };
    let match_limit = if deep_ontology_mode { 16 } else { 10 };
    let match_res_sql = format!(
        "SELECT id, \
         CASE WHEN object_type = 'Resource' AND COALESCE(properties->>'type', '') = 'resource-group' THEN 'ResourceGroup' ELSE object_type END, \
         {ENTITY_DISPLAY_NAME_SQL}, \
         COALESCE(properties->>'location', ''), revision, \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM ontology_resource {res_where} \
         ORDER BY {primary_rank_sql}, updated_at DESC \
         LIMIT {match_limit}"
    );
    // A group with leftover children but no entity of its own is retired, and two subscriptions can
    // hold groups of the same name, so the list follows the group entities by scope and name.
    let rg_inventory_sql = "WITH rg_entities AS ( \
                                SELECT \
                                    id, \
                                    split_part(id, '/', 1) AS scope_id, \
                                    lower(split_part(id, '/', 3)) AS rg_key, \
                                    COALESCE(NULLIF(trim(properties->>'name'), ''), split_part(id, '/', 3)) AS rg_name, \
                                    COALESCE(NULLIF(trim(properties->>'location'), ''), '') AS location, \
                                    COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), '') AS rg_state, \
                                    to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS updated_at \
                                FROM ontology_resource \
                                WHERE object_type = 'Resource' \
                                  AND ( \
                                      COALESCE(properties->>'type', '') = 'resource-group' \
                                      OR (split_part(id, '/', 2) = 'resource-group' AND split_part(id, '/', 4) = '') \
                                  ) \
                            ), \
                            rg_member_counts AS ( \
                                SELECT \
                                    split_part(id, '/', 1) AS scope_id, \
                                    lower(split_part(id, '/', 3)) AS rg_key, \
                                    count(*) FILTER (WHERE COALESCE(properties->>'type', '') <> 'resource-group') AS child_resources \
                                FROM ontology_resource \
                                WHERE object_type = 'Resource' \
                                  AND split_part(id, '/', 2) = 'resource-group' \
                                  AND split_part(id, '/', 3) <> '' \
                                GROUP BY 1, 2 \
                            ) \
                            SELECT \
                                e.id, e.rg_name, e.location, e.scope_id, \
                                COALESCE(m.child_resources, 0), \
                                COALESCE(e.updated_at, ''), \
                                COALESCE(e.rg_state, '') \
                            FROM rg_entities e \
                            LEFT JOIN rg_member_counts m ON e.scope_id = m.scope_id AND e.rg_key = m.rg_key \
                            ORDER BY 5 DESC, 2 ASC \
                            LIMIT 200";
    let type_loc_sql = "SELECT 'type' AS kind, COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' \
                        GROUP BY 2 \
                        UNION ALL \
                        SELECT 'loc' AS kind, COALESCE(NULLIF(trim(properties->>'location'), ''), 'global') AS label, count(*) AS cnt \
                        FROM ontology_resource WHERE object_type = 'Resource' \
                        GROUP BY 2 \
                        ORDER BY 1 ASC, 3 DESC, 2 ASC LIMIT 140";
    // Each list has its own limit, so that many stopped resources do not push out the workloads.
    let state_and_workloads_sql = "(SELECT 'anomaly' AS bucket, id, \
                                   COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS rtype, \
                                   COALESCE(NULLIF(trim(properties->>'name'), ''), id) AS rname, \
                                   split_part(id, '/', 3) AS rg, \
                                   COALESCE(NULLIF(trim(properties->>'location'), ''), '') AS loc, \
                                   COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), '') AS st, \
                                   COALESCE(NULLIF(trim(properties->'properties'->'sku'->>'name'), ''), '') AS meta, \
                                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts, \
                                   0 AS prio \
                                   FROM ontology_resource \
                                   WHERE object_type = 'Resource' \
                                     AND lower(COALESCE(properties->'properties'->>'state', properties->'properties'->>'status', properties->'properties'->'properties'->>'provisioningState', '')) ~ '(stop|dealloc|fail|degrad|unavail|pause|error|warn|unknown)' \
                                   ORDER BY rtype ASC, rname ASC LIMIT 1000) \
                                   UNION ALL \
                                   (SELECT 'workload' AS bucket, id, \
                                   COALESCE(NULLIF(trim(properties->>'type'), ''), object_type) AS rtype, \
                                   COALESCE(NULLIF(trim(properties->>'name'), ''), id) AS rname, \
                                   split_part(id, '/', 3) AS rg, \
                                   COALESCE(NULLIF(trim(properties->>'location'), ''), '') AS loc, \
                                   COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), '') AS st, \
                                   trim(both ' ' from concat_ws(',', \
                                       NULLIF(trim(properties->'properties'->'sku'->>'name'), ''), \
                                       CASE WHEN COALESCE(properties->'properties'->'properties'->>'adminUserEnabled', '') = 'true' THEN 'adm=true' END, \
                                       CASE WHEN lower(COALESCE(properties->'properties'->'properties'->>'publicNetworkAccess', '')) = 'disabled' THEN 'pub=Off' \
                                            WHEN lower(COALESCE(properties->'properties'->'properties'->>'publicNetworkAccess', '')) = 'enabled' THEN 'pub=On' END \
                                   )) AS meta, \
                                   to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts, \
                                   CASE \
                                       WHEN COALESCE(properties->>'type', '') IN ('postgresql-server', 'mysql-server', 'sql-database', 'sql-server', 'cosmos-db', 'mariadb-server', 'cache') THEN 1 \
                                       WHEN COALESCE(properties->>'type', '') IN ('compute.vm', 'kubernetes-cluster', 'kubernetes-node-pool') THEN 2 \
                                       WHEN COALESCE(properties->>'type', '') IN ('compute.container-app', 'compute.function', 'compute.vm-scale-set') THEN 3 \
                                       ELSE 4 END AS prio \
                                   FROM ontology_resource \
                                   WHERE object_type = 'Resource' \
                                     AND COALESCE(properties->>'type', '') IN ( \
                                         'postgresql-server', 'mysql-server', 'sql-database', 'sql-server', 'cosmos-db', 'mariadb-server', 'cache', \
                                         'compute.vm', 'kubernetes-cluster', 'kubernetes-node-pool', 'compute.container-app', 'compute.function', \
                                         'compute.vm-scale-set', 'object-storage', 'secret-store', 'container-registry', 'network.firewall', 'api-gateway' \
                                     ) \
                                   ORDER BY prio ASC, rtype ASC, rname ASC LIMIT 220) ORDER BY prio ASC, rtype ASC, rname ASC";
    let counts_and_freshness_sql = concat!(
        "WITH res_stats AS ( \
                             SELECT \
                                 count(*) AS total_all, \
                                 count(*) FILTER (WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%') AS azure_res, \
                                 count(*) FILTER (WHERE object_type = 'Rule') AS rules_cnt, \
                                 count(*) FILTER (WHERE object_type = 'PolicyArtifact') AS policies_cnt, \
                                 count(*) FILTER (WHERE id ILIKE '%focus-cost-export%') AS focus_cost_cnt, \
                                 count(DISTINCT object_type) AS distinct_types, \
                                 count(*) FILTER (WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%' AND (COALESCE(properties->>'type', '') = 'resource-group' OR (split_part(id, '/', 2) = 'resource-group' AND split_part(id, '/', 4) = ''))) AS rg_cnt, \
                                 COALESCE(min(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FILTER (WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%'), '') AS oldest_res, \
                                 COALESCE(max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FILTER (WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%'), '') AS newest_res, \
                                 count(*) FILTER (WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%' AND updated_at >= now() - interval '24 hours') AS updated_24h, \
                                 count(*) FILTER (WHERE object_type = 'EvidenceArtifact' AND id LIKE 'doc:%') AS doc_ev_cnt, \
                                 count(*) FILTER (WHERE object_type = 'FrameworkControl') AS fw_ctrl_cnt, \
                                 count(*) FILTER (WHERE object_type = 'Resource' AND lower(COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), properties->'properties'->'properties'->>'provisioningState', '')) ~ '(fail|degrad|unavail|error)') AS failed_cnt, \
                                 count(*) FILTER (WHERE object_type = 'Resource' AND lower(COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), properties->'properties'->'properties'->>'provisioningState', '')) ~ '(stop|dealloc|pause)') AS stopped_cnt \
                             FROM ontology_resource \
                         ), \
                         audit_stats AS ( \
                             SELECT \
                                 count(*) FILTER (WHERE created_at >= now() - interval '24 hours') AS audits_24h, \
                                 count(*) AS audits_total, \
                                 max(seq) AS max_seq, \
                                 COALESCE(max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')), '') AS latest_audit \
                             FROM audit_log \
                         ), \
                         inv_snap AS ( \
                             SELECT \
                                 completed_at AS ts, \
                                 COALESCE(to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS completed_at, \
                                 COALESCE(source, '') AS source \
                             FROM inventory_snapshot WHERE status = 'active' ORDER BY completed_at DESC LIMIT 1 \
                         ), \
                         obs_snap AS ( \
                             SELECT \
                                 updated_at AS ts, \
                                 COALESCE(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') AS verified_at, \
                                 COALESCE(NULLIF(trim(value->>'lane'), ''), 'azure_inventory_observer') AS source \
                             FROM state_kv \
                             WHERE (key = 'inventory-observer:latest-status' AND COALESCE(value->>'synced_at', '') <> '') \
                                OR (key = 'observation-campaign:source:inventory' AND lower(COALESCE(value->>'status', '')) IN ('healthy', 'ok')) \
                             ORDER BY updated_at DESC LIMIT 1 \
                         ), \
                         best_snap AS ( \
                             SELECT completed_at AS snap_at, source AS snap_source FROM ( \
                                 SELECT ts, completed_at, source FROM inv_snap \
                                 UNION ALL \
                                 SELECT ts, verified_at AS completed_at, source FROM obs_snap \
                             ) s WHERE completed_at <> '' ORDER BY ts DESC NULLS LAST LIMIT 1 \
                         ) \
                         SELECT \
                             r.total_all, r.azure_res, r.rules_cnt, r.policies_cnt, r.focus_cost_cnt, r.distinct_types, \
                             0::bigint, r.rg_cnt, \
                             COALESCE((SELECT snap_at FROM best_snap), ''), \
                             COALESCE((SELECT snap_source FROM best_snap), ''), \
                             r.oldest_res, r.newest_res, r.updated_24h, \
                             a.audits_24h, \
                             (SELECT count(*) FROM operational_state_transition WHERE recorded_at >= now() - interval '24 hours'), \
                             a.audits_total, a.max_seq, a.latest_audit, \
                             (SELECT count(*) FROM conversation_outbound_delivery), \
                             (SELECT count(*) FROM llm_invocation), \
                             (SELECT count(*) FROM knowledge_chunk WHERE COALESCE((metadata->>'active')::boolean, true) = true), \
                             ((SELECT count(*) FROM document_version WHERE active = true) + r.doc_ev_cnt), \
                             (SELECT count(*) FROM catalog_search_generation_document), \
                             r.fw_ctrl_cnt, \
                             (SELECT count(*) FROM ontology_link), \
                             (SELECT count(*) FROM state_kv kv WHERE ",
        crate::repos::overview::hil_park_pending_predicate_sql!(),
        "), r.failed_cnt, r.stopped_cnt FROM res_stats r CROSS JOIN audit_stats a"
    );
    let window_sql_interval: &'static str = match semantic_form
        .and_then(|f| f.time_window.as_deref())
        .map(str::trim)
    {
        Some("7d") => "7 days",
        Some("30d") => "30 days",
        Some("90d") => "90 days",
        Some("365d") => "365 days",
        Some("24h") => "24 hours",
        _ => {
            if prompt.contains("1년")
                || prompt.contains("작년")
                || prompt_lc_plan.contains("365d")
                || prompt_lc_plan.contains("last year")
            {
                "365 days"
            } else if prompt.contains("분기")
                || prompt.contains("90일")
                || prompt.contains("3개월")
                || prompt_lc_plan.contains("90d")
                || prompt_lc_plan.contains("quarter")
            {
                "90 days"
            } else if prompt.contains("한 달")
                || prompt.contains("한달")
                || prompt.contains("지난달")
                || prompt.contains("30일")
                || prompt_lc_plan.contains("30d")
                || prompt_lc_plan.contains("last month")
            {
                "30 days"
            } else if prompt.contains("일주일")
                || prompt.contains("지난주")
                || prompt.contains("7일")
                || prompt_lc_plan.contains("7d")
                || prompt_lc_plan.contains("last week")
            {
                "7 days"
            } else {
                "24 hours"
            }
        }
    };
    let recent_changes_sql = format!(
        "SELECT split_part(id, '/', 3), \
         COALESCE(NULLIF(trim(properties->>'type'), ''), object_type), \
         count(*), \
         max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) \
         FROM ontology_resource \
         WHERE object_type = 'Resource' AND updated_at >= now() - interval '{window_sql_interval}' \
         GROUP BY 1, 2 ORDER BY 3 DESC, 4 DESC LIMIT 25"
    );
    let recent_transitions_sql = "SELECT COALESCE(subject_type, ''), COALESCE(state_type, ''), \
                                  COALESCE(from_state, ''), COALESCE(to_state, ''), \
                                  to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                                  FROM operational_state_transition ORDER BY recorded_at DESC LIMIT 10";
    // Open and most severe first, so the capped list holds what an operator has to look at. The
    // latest closed ones keep places of their own, because a question can ask for them.
    let inc_sql = concat!(
        "SELECT correlation_id, st, projected_vertical, projected_severity, num, doc, title, opened \
         FROM (SELECT i.*, row_number() OVER (PARTITION BY closed ORDER BY \
                 CASE WHEN closed THEN 0 ELSE CASE lower(projected_severity) WHEN 'critical' THEN 0 \
                 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END END, last_seq DESC) AS rn \
           FROM (SELECT correlation_id, projected_vertical, projected_severity, last_seq, st, \
                   st IN ('resolved', 'closed') AS closed, num, doc, title, opened \
             FROM (SELECT correlation_id, projected_vertical, projected_severity, last_seq, ",
        crate::repos::overview::incident_state_sql!(),
        " AS st, COALESCE(canonical_incident_number, correlation_id) AS num, \
                   COALESCE(search_document, '') AS doc, \
                   COALESCE(history->0->'entry'->>'title', '') AS title, \
                   COALESCE(canonical_opened_at, '') AS opened \
                   FROM operator_incident_projection \
                   WHERE ",
        crate::repos::overview::current_incident_sql!(),
        ") p) i) r \
         WHERE rn <= CASE WHEN closed THEN 5 ELSE 20 END ORDER BY closed, rn"
    );

    let rules_sql = "SELECT id, \
                     COALESCE(properties->>'resource_type', properties->>'target_type', ''), \
                     COALESCE(properties->>'severity', 'medium'), \
                     COALESCE(properties->>'title', id) \
                     FROM ontology_resource \
                     WHERE object_type = 'Rule' \
                     ORDER BY CASE lower(COALESCE(properties->>'severity', '')) \
                         WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, id ASC \
                     LIMIT 80";
    let rag_terms = extract_bilingual_rag_terms(prompt);
    let prompt_emb_lit =
        pg_quote_literal(&crate::repos::governance::compute_deterministic_384_embedding(prompt));
    let (kc_where, kc_hybrid_order, kc_fallback_order, dv_where, cd_where) = if rag_terms.is_empty()
    {
        (
            String::from("WHERE COALESCE((metadata->>'active')::boolean, true) = true"),
            format!("ORDER BY embedding <=> {prompt_emb_lit}::vector ASC, created_at DESC"),
            String::from("ORDER BY created_at DESC"),
            String::from("WHERE active = true"),
            String::new(),
        )
    } else {
        let kc_or: Vec<String> = rag_terms
            .iter()
            .take(5)
            .map(|t| {
                let pat = quote_like_contains(t);
                format!("(text ILIKE {pat} ESCAPE '\\' OR metadata::text ILIKE {pat} ESCAPE '\\' OR doc_id ILIKE {pat} ESCAPE '\\')")
            })
            .collect();
        let dv_or: Vec<String> = rag_terms
            .iter()
            .take(5)
            .map(|t| {
                let pat = quote_like_contains(t);
                format!("(payload::text ILIKE {pat} ESCAPE '\\' OR document_id::text ILIKE {pat} ESCAPE '\\')")
            })
            .collect();
        let cd_or: Vec<String> = rag_terms
            .iter()
            .take(5)
            .map(|t| {
                let pat = quote_like_contains(t);
                format!("(text ILIKE {pat} ESCAPE '\\' OR rule_id ILIKE {pat} ESCAPE '\\')")
            })
            .collect();
        let kc_or_expr = kc_or.join(" OR ");
        (
            String::from("WHERE COALESCE((metadata->>'active')::boolean, true) = true"),
            format!("ORDER BY CASE WHEN ({kc_or_expr}) THEN 0 ELSE 1 END, embedding <=> {prompt_emb_lit}::vector ASC, created_at DESC"),
            format!("ORDER BY CASE WHEN ({kc_or_expr}) THEN 0 ELSE 1 END, created_at DESC"),
            format!("WHERE active = true AND ({})", dv_or.join(" OR ")),
            format!("WHERE {}", cd_or.join(" OR ")),
        )
    };
    let build_rag_unified_sql = |kc_order_clause: &str, include_vec_dist: bool| {
        let kc_vdist_expr = if include_vec_dist {
            format!("COALESCE(ROUND((embedding <=> {prompt_emb_lit}::vector)::numeric, 4)::text, '1.0')")
        } else {
            String::from("'1.0'")
        };
        format!(
            "SELECT 'knowledge_chunk' AS src, COALESCE(NULLIF(trim(doc_id), ''), chunk_id) AS doc_id, \
             COALESCE(NULLIF(trim(metadata->>'title'), ''), NULLIF(trim(metadata->>'filename'), ''), NULLIF(trim(source_ref), ''), doc_id) AS title, \
             COALESCE(NULLIF(trim(metadata->>'section'), ''), NULLIF(trim(metadata->>'heading'), ''), '') AS sec, \
             left(COALESCE(text, ''), 1200) AS body, \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts, \
             {kc_vdist_expr} AS vdist \
             FROM (SELECT * FROM knowledge_chunk {kc_where} {kc_order_clause} LIMIT 60) kc \
             UNION ALL \
             SELECT 'document_version' AS src, document_id::text AS doc_id, \
             COALESCE(NULLIF(trim(payload->>'title'), ''), NULLIF(trim(payload->>'filename'), ''), NULLIF(trim(payload->>'name'), ''), document_id::text) AS title, \
             COALESCE(NULLIF(trim(payload->>'category'), ''), state) AS sec, \
             left(COALESCE(NULLIF(trim(payload->>'content'), ''), NULLIF(trim(payload->>'text'), ''), NULLIF(trim(payload->>'summary'), ''), payload::text), 1200) AS body, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts, \
             '1.0' AS vdist \
             FROM (SELECT * FROM document_version {dv_where} ORDER BY updated_at DESC LIMIT 30) dv \
             UNION ALL \
             SELECT 'catalog_document' AS src, rule_id AS doc_id, '' AS title, COALESCE(document_kind, 'rule') AS sec, \
             left(COALESCE(text, ''), 900) AS body, '' AS ts, '1.0' AS vdist \
             FROM (SELECT * FROM catalog_search_generation_document {cd_where} ORDER BY ordinal ASC LIMIT 60) cd"
        )
    };
    let rag_unified_sql = build_rag_unified_sql(&kc_hybrid_order, true);
    let rag_unified_fallback_sql = build_rag_unified_sql(&kc_fallback_order, false);

    let (match_q, counts_q, inc_q, inc_cnt_q, census, initial_rag_q_raw) = tokio::join!(
        db.query_single_readonly(&match_res_sql),
        db.query_single_readonly(counts_and_freshness_sql),
        db.query_single_readonly(inc_sql),
        db.query_single_readonly(crate::repos::overview::INCIDENT_COUNTS_SQL),
        query_ledger_census(db, prompt),
        async {
            if prompt.trim().is_empty() {
                None
            } else {
                Some(match db.query_single_readonly(&rag_unified_sql).await {
                    Ok(qr) => Ok(qr),
                    Err(_) => db.query_single_readonly(&rag_unified_fallback_sql).await,
                })
            }
        }
    );
    // Single bounded cold-start retry if counts_q transiently fails right after server restart
    let counts_res = match counts_q {
        Ok(res) => res,
        Err(_) => {
            let counts_q_retry = db.query_single_readonly(counts_and_freshness_sql).await;
            match counts_q_retry {
                Ok(res) => res,
                Err(_) => return None,
            }
        }
    };
    let cr = counts_res.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let resources_total = cell_i64(cr, 0).unwrap_or(0);
    let azure_resources_total = cell_i64(cr, 1).unwrap_or(0);
    let rules_total = cell_i64(cr, 2).unwrap_or(0);
    let policies_total = cell_i64(cr, 3).unwrap_or(0);
    let focus_cost_export_count = cell_i64(cr, 4).unwrap_or(0);
    let distinct_object_types = cell_i64(cr, 5).unwrap_or(0);
    let connected_nodes = cell_i64(cr, 6).unwrap_or(0);
    let latest_snapshot_at = cell_str(cr, 8);
    let latest_snapshot_source = cell_str(cr, 9);
    let oldest_resource_updated_at = cell_str(cr, 10);
    let newest_resource_updated_at = cell_str(cr, 11);
    let resources_updated_24h = cell_i64(cr, 12).unwrap_or(0);
    let audits_24h = cell_i64(cr, 13).unwrap_or(0);
    let transitions_24h = cell_i64(cr, 14).unwrap_or(0);
    let audits_total = cell_i64(cr, 15).unwrap_or(0);
    let latest_audit_seq = cell_i64(cr, 16);
    let latest_audit_at = cell_str(cr, 17);
    let deliveries_total = cell_i64(cr, 18).unwrap_or(0);
    let llm_invocations_total = cell_i64(cr, 19).unwrap_or(0);
    let knowledge_chunks_total = cell_i64(cr, 20).unwrap_or(0);
    let document_versions_total = cell_i64(cr, 21).unwrap_or(0);
    let catalog_documents_total = cell_i64(cr, 22).unwrap_or(0);
    let framework_controls_total = cell_i64(cr, 23).unwrap_or(0);
    let links_count_fingerprint = cell_i64(cr, 24).unwrap_or(0);
    let hil_pending_total = cell_i64(cr, 25).unwrap_or(0);
    // Counted over every resource, because the lists below are cut.
    let failed_resources_total = cell_i64(cr, 26).unwrap_or(0);
    let stopped_or_deallocated_total = cell_i64(cr, 27).unwrap_or(0);

    // Fingerprint-validated in-memory snapshot cache (instant invalidation on any DB resource/link/doc/observer change)
    let snap_fingerprint = format!(
        "{resources_total}|{newest_resource_updated_at}|{latest_snapshot_at}|{knowledge_chunks_total}|{document_versions_total}|{catalog_documents_total}|{rules_total}|{links_count_fingerprint}"
    );
    let cached_hit: Option<CachedChatSnapshot> = {
        let guard = chat_snapshot_cache().read().await;
        guard
            .as_ref()
            .filter(|c| {
                c.fingerprint == snap_fingerprint && c.cached_at.elapsed() < CHAT_SNAPSHOT_TTL
            })
            .cloned()
    };

    let parse_state_rows = |rows: &[Vec<Option<String>>]| -> Vec<ChatResourceStateRow> {
        rows.iter()
            .filter_map(|row| {
                let name = cell_str(row, 2);
                if name.trim().is_empty() {
                    return None;
                }
                Some(ChatResourceStateRow {
                    id: cell_str(row, 0),
                    resource_type: cell_str(row, 1),
                    name,
                    resource_group: cell_str(row, 3),
                    location: cell_str(row, 4),
                    state: cell_str(row, 5),
                    sku: cell_str(row, 6),
                    updated_at: cell_str(row, 7),
                })
            })
            .collect()
    };

    let links_meta_sql = "SELECT count(*), count(DISTINCT l.link_type), \
                          count(*) FILTER (WHERE rf.id IS NULL OR rt.id IS NULL) \
                          FROM ontology_link l \
                          LEFT JOIN ontology_resource rf ON rf.id = l.from_id \
                          LEFT JOIN ontology_resource rt ON rt.id = l.to_id";
    let connected_nodes_sql = "WITH linked AS ( \
                                   SELECT from_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                                   UNION \
                                   SELECT to_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                               ) \
                               SELECT \
                                   count(l.nid) AS total_connected, \
                                   count(l.nid) FILTER (WHERE r.object_type = 'Resource' AND r.id NOT LIKE 'doc:%') AS azure_connected \
                               FROM ontology_resource r \
                               LEFT JOIN linked l ON l.nid = r.id";
    let isolated_by_type_sql = "WITH linked AS ( \
                                    SELECT from_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                                    UNION \
                                    SELECT to_id AS nid FROM ontology_link WHERE link_type <> 'resource_classified_as' \
                                ) \
                                SELECT r.object_type, count(*) \
                                FROM ontology_resource r \
                                LEFT JOIN linked l ON l.nid = r.id \
                                WHERE l.nid IS NULL \
                                GROUP BY r.object_type \
                                ORDER BY 2 DESC, 1 ASC \
                                LIMIT 12";
    let link_types_sql = "SELECT DISTINCT link_type FROM ontology_link ORDER BY link_type ASC LIMIT 80";
    let sample_links_sql = "SELECT link_type, from_id, to_id FROM ontology_link \
                            ORDER BY CASE link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 \
                                     WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 \
                                     WHEN 'contains' THEN 9 ELSE 5 END ASC, created_at DESC LIMIT 5";
    // The totals are window sums over every group, because the groups themselves are capped.
    let rule_findings_sql = "SELECT rule_id, COALESCE(NULLIF(trim(severity), ''), 'medium'), count(*), \
                             sum(count(*)) OVER () \
                             FROM ontology_finding WHERE state = 'open' \
                             GROUP BY 1, 2 \
                             ORDER BY 3 DESC, 1 ASC \
                             LIMIT 500";
    let was_cache_hit = cached_hit.is_some();
    let rag_failed = matches!(initial_rag_q_raw, Some(Err(_)));
    let initial_rag_rows: Option<Vec<(String, String, String, String, String, String, f64)>> =
        initial_rag_q_raw.and_then(|res| {
            res.ok().map(|u_res| {
                u_res
                    .rows
                    .iter()
                    .map(|row| {
                        (
                            cell_str(row, 0),
                            cell_str(row, 1),
                            cell_str(row, 2),
                            cell_str(row, 3),
                            cell_str(row, 4),
                            cell_str(row, 5),
                            cell_str(row, 6).parse::<f64>().unwrap_or(1.0),
                        )
                    })
                    .collect()
            })
        });
    let mut unmeasured: Vec<(&'static str, &'static str)> = Vec::new();
    let mut note_failed = |failed: bool, ko: &'static str, en: &'static str| {
        if failed {
            unmeasured.push((ko, en));
        }
    };
    note_failed(match_q.is_err(), "질문과 일치하는 리소스", "resources that match the question");
    note_failed(inc_q.is_err() || inc_cnt_q.is_err(), "인시던트", "incidents");
    note_failed(rag_failed, "문서 검색", "document search");
    let snapshot = if let Some(hit) = cached_hit {
        hit
    } else {
        let (
            rg_q,
            type_loc_q,
            state_wl_q,
            rules_q,
            rule_findings_q,
            links_cnt_q,
            connected_q,
            isolated_types_q,
            link_types_q,
            sample_links_q,
        ) = tokio::join!(
            db.query_single_readonly(rg_inventory_sql),
            db.query_single_readonly(type_loc_sql),
            db.query_single_readonly(state_and_workloads_sql),
            db.query_single_readonly(rules_sql),
            db.query_single_readonly(rule_findings_sql),
            db.query_single_readonly(links_meta_sql),
            db.query_single_readonly(connected_nodes_sql),
            db.query_single_readonly(isolated_by_type_sql),
            db.query_single_readonly(link_types_sql),
            db.query_single_readonly(sample_links_sql),
        );
        let failed_reads = [
            (rg_q.is_err(), "리소스 그룹", "resource groups"),
            (type_loc_q.is_err(), "리소스 유형과 리전", "resource types and regions"),
            (state_wl_q.is_err(), "리소스 상태", "resource states"),
            (rules_q.is_err(), "규칙 목록", "the rule list"),
            (rule_findings_q.is_err(), "규칙 위반", "rule violations"),
            (
                links_cnt_q.is_err()
                    || connected_q.is_err()
                    || isolated_types_q.is_err()
                    || link_types_q.is_err()
                    || sample_links_q.is_err(),
                "리소스 관계",
                "resource relations",
            ),
        ];
        let complete = failed_reads.iter().all(|(failed, ..)| !failed);
        for (failed, ko, en) in failed_reads {
            note_failed(failed, ko, en);
        }
        let lmr = links_cnt_q
            .ok()
            .and_then(|r| r.rows.into_iter().next())
            .unwrap_or_default();
        let links_total = cell_i64(&lmr, 0).unwrap_or(0);
        let distinct_link_types = cell_i64(&lmr, 1).unwrap_or(0);
        let broken_links = cell_i64(&lmr, 2).unwrap_or(0);
        let conn_row = connected_q
            .ok()
            .and_then(|r| r.rows.into_iter().next())
            .unwrap_or_default();
        let snap_connected_nodes = cell_i64(&conn_row, 0).unwrap_or(0);
        let snap_azure_connected_nodes = cell_i64(&conn_row, 1).unwrap_or(0);
        let isolated_by_type: Vec<(String, i64)> = isolated_types_q
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .filter_map(|row| {
                        let ot = cell_str(row, 0);
                        let cnt = cell_i64(row, 1).unwrap_or(0);
                        if ot.trim().is_empty() || cnt <= 0 {
                            None
                        } else {
                            Some((ot, cnt))
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let observed_resource_groups: Vec<ChatResourceGroupRow> = rg_q
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .filter_map(|row| {
                        let name = cell_str(row, 1);
                        if name.trim().is_empty() {
                            return None;
                        }
                        Some(ChatResourceGroupRow {
                            id: cell_str(row, 0),
                            name,
                            location: cell_str(row, 2),
                            scope_id: cell_str(row, 3),
                            resource_count: cell_i64(row, 4).unwrap_or(0),
                            updated_at: cell_str(row, 5),
                            state: cell_str(row, 6),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut resource_type_counts: Vec<(String, i64)> = Vec::new();
        let mut location_counts: Vec<(String, i64)> = Vec::new();
        if let Ok(tl_res) = type_loc_q {
            for row in &tl_res.rows {
                let kind = cell_str(row, 0);
                let label = cell_str(row, 1);
                let cnt = cell_i64(row, 2).unwrap_or(0);
                if label.trim().is_empty() || cnt <= 0 {
                    continue;
                }
                if kind == "type" {
                    resource_type_counts.push((label, cnt));
                } else if kind == "loc" {
                    location_counts.push((label, cnt));
                }
            }
        }

        let mut state_anomalies: Vec<ChatResourceStateRow> = Vec::new();
        let mut key_workload_states: Vec<ChatResourceStateRow> = Vec::new();
        if let Ok(sw_res) = state_wl_q {
            for row in &sw_res.rows {
                let bucket = cell_str(row, 0);
                let name = cell_str(row, 3);
                if name.trim().is_empty() {
                    continue;
                }
                let item = ChatResourceStateRow {
                    id: cell_str(row, 1),
                    resource_type: cell_str(row, 2),
                    name,
                    resource_group: cell_str(row, 4),
                    location: cell_str(row, 5),
                    state: cell_str(row, 6),
                    sku: cell_str(row, 7),
                    updated_at: cell_str(row, 8),
                };
                if bucket == "anomaly" {
                    state_anomalies.push(item);
                } else {
                    key_workload_states.push(item);
                }
            }
        }

        let mut sp_map: std::collections::BTreeMap<String, ChatSecurityPostureRow> =
            std::collections::BTreeMap::new();
        for (rt, cnt) in &resource_type_counts {
            if matches!(
                rt.as_str(),
                "container-registry"
                    | "object-storage"
                    | "secret-store"
                    | "postgresql-server"
                    | "kubernetes-cluster"
                    | "network.nsg"
                    | "network.private-endpoint"
                    | "authorization.role-assignment"
                    | "managed-identity"
            ) {
                sp_map.entry(rt.clone()).or_insert(ChatSecurityPostureRow {
                    resource_type: rt.clone(),
                    total: *cnt,
                    admin_on: 0,
                    pub_on: 0,
                    pub_off: 0,
                });
            }
        }
        for w in &key_workload_states {
            if let Some(entry) = sp_map.get_mut(&w.resource_type) {
                let meta_lc = w.sku.to_ascii_lowercase();
                if meta_lc.contains("adm=true") {
                    entry.admin_on += 1;
                }
                if meta_lc.contains("pub=on") {
                    entry.pub_on += 1;
                }
                if meta_lc.contains("pub=off") {
                    entry.pub_off += 1;
                }
            }
        }
        let security_posture: Vec<ChatSecurityPostureRow> = sp_map.into_values().collect();

        let observed_rules: Vec<ChatRuleSummaryRow> = rules_q
            .ok()
            .map(|r| {
                r.rows
                    .iter()
                    .filter_map(|row| {
                        let rid = cell_str(row, 0);
                        if rid.trim().is_empty() {
                            return None;
                        }
                        let rtype = cell_str(row, 1);
                        let sev = cell_str(row, 2);
                        let raw_title = cell_str(row, 3);
                        let ko = human_rule_ko(&rid);
                        Some(ChatRuleSummaryRow {
                            title_ko: if ko.is_empty() { raw_title } else { ko },
                            rule_id: rid,
                            resource_type: rtype,
                            severity: sev,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let rag_raw_rows: Vec<(String, String, String, String, String, String, f64)> =
            if let Some(rows) = initial_rag_rows.as_ref() {
                rows.clone()
            } else {
                let rag_unified_q = match db.query_single_readonly(&rag_unified_sql).await {
                    Ok(qr) => Ok(qr),
                    Err(_) => db.query_single_readonly(&rag_unified_fallback_sql).await,
                };
                rag_unified_q
                    .ok()
                    .map(|u_res| {
                        u_res
                            .rows
                            .iter()
                            .map(|row| {
                                (
                                    cell_str(row, 0),
                                    cell_str(row, 1),
                                    cell_str(row, 2),
                                    cell_str(row, 3),
                                    cell_str(row, 4),
                                    cell_str(row, 5),
                                    cell_str(row, 6).parse::<f64>().unwrap_or(1.0),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            };

        let snap_kst = if !newest_resource_updated_at.is_empty() {
            format_iso_utc_to_kst(&newest_resource_updated_at)
        } else if !latest_audit_at.is_empty() {
            format_iso_utc_to_kst(&latest_audit_at)
        } else {
            String::from("현재 실측 스냅샷")
        };
        let cached_link_types: Vec<String> = link_types_q
            .map(|r| {
                r.rows
                    .iter()
                    .map(|row| cell_str(row, 0))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let cached_sample_links: Vec<ChatLinkRow> = sample_links_q
            .map(|r| {
                r.rows
                    .iter()
                    .map(|row| ChatLinkRow {
                        link_type: cell_str(row, 0),
                        from_id: cell_str(row, 1),
                        to_id: cell_str(row, 2),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let rule_findings_rows = rule_findings_q.ok();
        let rule_findings_total: i64 = rule_findings_rows
            .as_ref()
            .and_then(|r| r.rows.first())
            .and_then(|row| cell_i64(row, 3))
            .unwrap_or(0);
        let rule_finding_counts: Vec<(String, String, i64)> = rule_findings_rows
            .map(|r| {
                r.rows
                    .iter()
                    .filter_map(|row| {
                        let rid = cell_str(row, 0);
                        let sev = cell_str(row, 1);
                        let cnt = cell_i64(row, 2).unwrap_or(0);
                        if rid.trim().is_empty() || cnt <= 0 {
                            None
                        } else {
                            Some((rid, sev, cnt))
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();

        let built = CachedChatSnapshot {
            fingerprint: snap_fingerprint,
            cached_at: Instant::now(),
            snapshot_kst: snap_kst,
            cached_link_types,
            cached_sample_links,
            links_total,
            distinct_link_types,
            broken_links,
            connected_nodes: snap_connected_nodes,
            azure_connected_nodes: snap_azure_connected_nodes,
            isolated_by_type,
            observed_resource_groups,
            resource_type_counts,
            location_counts,
            state_anomalies,
            key_workload_states,
            security_posture,
            observed_rules,
            rule_findings_total,
            rule_finding_counts,
            rag_raw_rows,
        };
        // A partial reading is used once and not kept for the next questions.
        if complete {
            let mut guard = chat_snapshot_cache().write().await;
            *guard = Some(built.clone());
        }
        built
    };

    let connected_nodes = if connected_nodes > 0 {
        connected_nodes
    } else {
        snapshot.connected_nodes
    };
    let azure_connected_nodes = snapshot.azure_connected_nodes;
    let isolated_by_type = snapshot.isolated_by_type;
    let links_total = snapshot.links_total;
    let distinct_link_types = snapshot.distinct_link_types;
    let broken_links = snapshot.broken_links;
    let observed_resource_groups = snapshot.observed_resource_groups;
    let resource_type_counts = snapshot.resource_type_counts;
    let location_counts = snapshot.location_counts;
    let state_anomalies = snapshot.state_anomalies;
    let key_workload_states = snapshot.key_workload_states;
    let security_posture = snapshot.security_posture;
    let observed_rules = snapshot.observed_rules;
    let rule_findings_total = snapshot.rule_findings_total;
    let rule_finding_counts = snapshot.rule_finding_counts;
    let rag_raw_rows = if was_cache_hit {
        initial_rag_rows.unwrap_or(snapshot.rag_raw_rows)
    } else {
        snapshot.rag_raw_rows
    };

    let resource_groups_total = cell_i64(cr, 7)
        .unwrap_or(0)
        .max(i64::try_from(observed_resource_groups.len()).unwrap_or(0));
    let (changes_q, trans_q) = if change_prompt {
        let (cq, tq) = tokio::join!(
            db.query_single_readonly(&recent_changes_sql),
            db.query_single_readonly(recent_transitions_sql),
        );
        note_failed(cq.is_err() || tq.is_err(), "최근 변경", "recent changes");
        (cq.ok(), tq.ok())
    } else {
        (None, None)
    };

    let recent_changes: Vec<ChatChangeSummaryRow> = changes_q
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatChangeSummaryRow {
                    resource_group: cell_str(row, 0),
                    resource_type: cell_str(row, 1),
                    updated_count: cell_i64(row, 2).unwrap_or(0),
                    latest_updated_at: cell_str(row, 3),
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_transitions: Vec<ChatTransitionRow> = trans_q
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatTransitionRow {
                    subject_type: cell_str(row, 0),
                    state_type: cell_str(row, 1),
                    from_state: cell_str(row, 2),
                    to_state: cell_str(row, 3),
                    recorded_at: cell_str(row, 4),
                })
                .collect()
        })
        .unwrap_or_default();

    let mut scoped_rg_name = String::new();
    let mut scoped_rg_type_counts: Vec<(String, i64)> = Vec::new();
    let mut scoped_rg_resources: Vec<ChatResourceStateRow> = Vec::new();
    if !observed_resource_groups.is_empty() {
        let prompt_lc_rg = prompt.to_ascii_lowercase();
        let selected_clean_rg = chat_scope_query_value(selected_node).to_ascii_lowercase();
        // Prefer an explicit RG name mentioned in the user's prompt (longest match first)
        let mut matched_rg: Option<&ChatResourceGroupRow> = observed_resource_groups
            .iter()
            .filter(|rg| {
                let n = rg.name.to_ascii_lowercase();
                n.len() >= 4 && prompt_lc_rg.contains(&n)
            })
            .max_by_key(|rg| rg.name.len());
        if matched_rg.is_none()
            && !is_sentinel_scope(&selected_clean_rg)
            && !rg_prompt
            && !inv_prompt
        {
            matched_rg = observed_resource_groups
                .iter()
                .find(|rg| rg.name.eq_ignore_ascii_case(&selected_clean_rg));
        }
        if let Some(target_rg) = matched_rg {
            scoped_rg_name = target_rg.name.clone();
            let rg_lit = pg_quote_literal(&target_rg.name.to_ascii_lowercase());
            let scoped_types_sql = format!(
                "SELECT COALESCE(NULLIF(trim(properties->>'type'), ''), object_type), count(*) \
                 FROM ontology_resource \
                 WHERE object_type = 'Resource' \
                   AND lower(split_part(id, '/', 3)) = {rg_lit} \
                   AND COALESCE(properties->>'type', '') <> 'resource-group' \
                 GROUP BY 1 ORDER BY 2 DESC, 1 ASC LIMIT 50"
            );
            let scoped_res_sql = format!(
                "SELECT id, \
                        COALESCE(NULLIF(trim(properties->>'type'), ''), object_type), \
                        COALESCE(NULLIF(trim(properties->>'name'), ''), id), \
                        split_part(id, '/', 3), \
                        COALESCE(NULLIF(trim(properties->>'location'), ''), ''), \
                        COALESCE(NULLIF(trim(properties->'properties'->>'state'), ''), NULLIF(trim(properties->'properties'->>'status'), ''), NULLIF(trim(properties->'properties'->'properties'->>'provisioningState'), ''), ''), \
                        COALESCE(NULLIF(trim(properties->'properties'->'sku'->>'name'), ''), ''), \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM ontology_resource \
                 WHERE object_type = 'Resource' \
                   AND lower(split_part(id, '/', 3)) = {rg_lit} \
                   AND COALESCE(properties->>'type', '') <> 'resource-group' \
                 ORDER BY CASE \
                     WHEN lower(COALESCE(properties->'properties'->>'state', properties->'properties'->>'status', '')) ~ '(fail|degrad|unavail|stop|dealloc)' THEN 0 \
                     WHEN COALESCE(properties->>'type', '') IN ('kubernetes-cluster','kubernetes-node-pool','postgresql-server','compute.vm','compute.container-app','compute.function','compute.vm-scale-set','object-storage','secret-store','container-registry','network.vnet','network.firewall','api-gateway','log-workspace','application-insights') THEN 1 \
                     WHEN COALESCE(properties->>'type', '') = 'authorization.role-assignment' THEN 9 \
                     ELSE 3 END, 2 ASC, 3 ASC LIMIT 60"
            );
            let (st_q, sr_q) = tokio::join!(
                db.query_single_readonly(&scoped_types_sql),
                db.query_single_readonly(&scoped_res_sql),
            );
            if let Ok(st_res) = st_q {
                scoped_rg_type_counts = st_res
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let rt = cell_str(row, 0);
                        let cnt = cell_i64(row, 1).unwrap_or(0);
                        if rt.trim().is_empty() || cnt <= 0 {
                            None
                        } else {
                            Some((rt, cnt))
                        }
                    })
                    .collect();
            }
            if let Ok(sr_res) = sr_q {
                scoped_rg_resources = parse_state_rows(&sr_res.rows);
            }
        }
    }

    let explicit_rg_requested_missing = {
        let mut requested_rgs: Vec<String> = Vec::new();
        for tok in prompt.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')) {
            let tl = tok.trim().to_ascii_lowercase();
            if tl.starts_with("rg-") && tl.len() >= 5 {
                requested_rgs.push(tl);
            }
        }
        !requested_rgs.is_empty()
            && !requested_rgs.iter().any(|req_rg| {
                observed_resource_groups
                    .iter()
                    .any(|g| g.name.eq_ignore_ascii_case(req_rg))
            })
    };
    let mut matched_resources: Vec<ChatResourceRow> =
        if form_verified_absence || non_resource_ledger_only || explicit_rg_requested_missing {
            Vec::new()
        } else if !scoped_rg_resources.is_empty() {
            scoped_rg_resources
                .iter()
                .take(6)
                .map(|row| ChatResourceRow {
                    id: row.id.clone(),
                    object_type: row.resource_type.clone(),
                    name: row.name.clone(),
                    location: row.location.clone(),
                    revision: 1,
                    updated_at: row.updated_at.clone(),
                })
                .collect()
        } else if rg_prompt && !observed_resource_groups.is_empty() {
            observed_resource_groups
                .iter()
                .take(6)
                .map(|rg| ChatResourceRow {
                    id: rg.id.clone(),
                    object_type: String::from("ResourceGroup"),
                    name: rg.name.clone(),
                    location: rg.location.clone(),
                    revision: rg.resource_count,
                    updated_at: rg.updated_at.clone(),
                })
                .collect()
        } else if state_prompt && !state_anomalies.is_empty() {
            state_anomalies
                .iter()
                .take(6)
                .map(|row| ChatResourceRow {
                    id: row.id.clone(),
                    object_type: row.resource_type.clone(),
                    name: row.name.clone(),
                    location: row.location.clone(),
                    revision: 1,
                    updated_at: row.updated_at.clone(),
                })
                .collect()
        } else {
            match_q
                .ok()
                .map(|r| {
                    r.rows
                        .iter()
                        .map(|row| {
                            let id = cell_str(row, 0);
                            let obj_type = cell_str(row, 1);
                            let raw_name = cell_str(row, 2);
                            let display_name = display_name_for_entity(&id, &obj_type, &raw_name);
                            ChatResourceRow {
                                id,
                                object_type: obj_type,
                                name: display_name,
                                location: cell_str(row, 3),
                                revision: cell_i64(row, 4).unwrap_or(0),
                                updated_at: cell_str(row, 5),
                            }
                        })
                        .collect()
                })
                .unwrap_or_default()
        };

    let keyword_matched = (rg_prompt && !observed_resource_groups.is_empty())
        || (inv_prompt && !resource_type_counts.is_empty())
        || (state_prompt && (!state_anomalies.is_empty() || !key_workload_states.is_empty()))
        || (change_prompt
            && (!recent_changes.is_empty() || !newest_resource_updated_at.is_empty()))
        || (!keywords.is_empty() && !matched_resources.is_empty());
    // Only populate generic recent-resource samples when the user did NOT ask about a specific
    // resource/keyword. Never substitute unrelated resources (e.g. avatar-worker-01) when a
    // specific target such as `firewall` has 0 direct matches in ontology_resource.
    if matched_resources.is_empty()
        && !form_verified_absence
        && !non_resource_ledger_only
        && !incident_prompt
        && !iam_prompt
        && keywords.is_empty()
        && !rg_prompt
        && !state_prompt
    {
        let fallback_sql = format!(
            "SELECT id, \
             CASE WHEN object_type = 'Resource' AND COALESCE(properties->>'type', '') = 'resource-group' THEN 'ResourceGroup' ELSE object_type END, \
             {ENTITY_DISPLAY_NAME_SQL}, \
             COALESCE(properties->>'location', ''), revision, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM ontology_resource WHERE object_type = 'Resource' \
             ORDER BY updated_at DESC LIMIT 5"
        );
        if let Ok(fb) = db.query_single_readonly(&fallback_sql).await {
            matched_resources = fb
                .rows
                .iter()
                .map(|row| {
                    let id = cell_str(row, 0);
                    let obj_type = cell_str(row, 1);
                    let raw_name = cell_str(row, 2);
                    let display_name = display_name_for_entity(&id, &obj_type, &raw_name);
                    ChatResourceRow {
                        id,
                        object_type: obj_type,
                        name: display_name,
                        location: cell_str(row, 3),
                        revision: cell_i64(row, 4).unwrap_or(0),
                        updated_at: cell_str(row, 5),
                    }
                })
                .collect();
        }
    }

    let incidents: Vec<ChatIncidentRow> = inc_q
        .ok()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    let doc = cell_str(row, 5);
                    ChatIncidentRow {
                        correlation_id: cell_str(row, 0),
                        state: cell_str(row, 1),
                        vertical: cell_str(row, 2),
                        severity: cell_str(row, 3),
                        incident_number: cell_str(row, 4),
                        target_resource: extract_incident_target_resource(&doc),
                        title: census.with_subscription_names(&cell_str(row, 6)),
                        opened_at: cell_str(row, 7),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    // The list above holds at most 25 rows, so its length is not the total.
    let incident_counts = inc_cnt_q
        .ok()
        .and_then(|res| res.rows.into_iter().next())
        .unwrap_or_default();
    let listed = |open_only: bool| {
        incidents
            .iter()
            .filter(|i| !open_only || is_open_incident_state(&i.state))
            .count() as i64
    };
    let incidents_total = cell_i64(&incident_counts, 0).unwrap_or_else(|| listed(false));
    let incidents_open_total = cell_i64(&incident_counts, 1).unwrap_or_else(|| listed(true));
    let step1_ms = u64::try_from(t1.elapsed().as_millis()).unwrap_or(1).max(1);

    // Stage 2 + Stage 3 DB queries run concurrently (Stage 3 has no dependency on Stage 2)
    let t2 = Instant::now();
    let links_limit = if deep_ontology_mode { 20 } else { 8 };
    let want_links = !form_verified_absence
        && !non_resource_ledger_only
        && !explicit_rg_requested_missing
        && !iam_prompt
        && (topology_prompt
            || (deep_ontology_mode
                && !hil_prompt
                && !rule_prompt
                && !audit_prompt
                && !cost_prompt)
            || (!state_prompt && !rg_prompt && !inv_prompt && !matched_resources.is_empty()));
    let links_sql = if !want_links {
        String::from("SELECT link_type, from_id, to_id FROM ontology_link WHERE 1 = 0")
    } else if !matched_resources.is_empty() {
        let quoted_ids: Vec<String> = matched_resources
            .iter()
            .take(if deep_ontology_mode { 12 } else { 5 })
            .map(|r| pg_quote_literal(&r.id))
            .collect();
        let in_list = quoted_ids.join(", ");
        format!(
            "SELECT link_type, from_id, to_id FROM ontology_link \
             WHERE from_id IN ({in_list}) OR to_id IN ({in_list}) \
             ORDER BY CASE link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 WHEN 'contains' THEN 9 ELSE 5 END ASC, created_at DESC LIMIT {links_limit}"
        )
    } else {
        format!("SELECT link_type, from_id, to_id FROM ontology_link ORDER BY CASE link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 WHEN 'contains' THEN 9 ELSE 5 END ASC, created_at DESC LIMIT {links_limit}")
    };
    let audit_limit = if audit_prompt || window_sql_interval != "24 hours" {
        15
    } else {
        5
    };
    let recent_audit_sql = format!(
        "SELECT seq, actor, action_kind, mode, COALESCE(correlation_id, ''), \
         entry_hash, \
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(entry->'payload'->>'resource_id', entry->>'resource_id', entry->>'target', entry->>'resource_type', ''), \
         COALESCE(entry->>'rule_id', ''), \
         COALESCE(entry->>'remediation_action', entry->>'action_type', ''), \
         COALESCE(entry->>'severity', '') \
         FROM audit_log \
         WHERE created_at >= now() - interval '{window_sql_interval}' \
         ORDER BY seq DESC LIMIT {audit_limit}"
    );
    let code_sec_sql = "SELECT key, value::text, \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                        FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%' \
                        AND key NOT LIKE '%:artifacts%' ORDER BY updated_at DESC LIMIT 8";
    let code_sec_art_sql = "SELECT key, value::jsonb->>'sarif', \
                            to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                            FROM state_kv WHERE key LIKE 'runtime:code-security-issues:%:artifacts%' \
                            ORDER BY updated_at DESC LIMIT 8";
    let want_code_sec = is_security_prompt(prompt) || is_code_security_evidence_prompt(prompt);

    let audit_actor_24h_sql = format!(
        "SELECT COALESCE(NULLIF(trim(actor), ''), 'unknown') AS act, count(*) AS cnt \
         FROM audit_log WHERE created_at >= now() - interval '{window_sql_interval}' \
         GROUP BY 1 ORDER BY 2 DESC LIMIT 12"
    );
    let telemetry_logs_kv_sql =
        "SELECT value::text FROM state_kv WHERE key = 'observation-campaign:source:logs' LIMIT 1";
    let telemetry_denials_sql = "SELECT disposition, COUNT(*) FROM telemetry_permission_decision_ledger \
                                 WHERE disposition IN ('deny_permanent','deny_until_ttl','deny_with_downgrade','deny_once') \
                                 GROUP BY disposition ORDER BY COUNT(*) DESC LIMIT 6";
    let telemetry_receipts_sql = "SELECT outcome_code, privacy_level, COUNT(*) \
                                  FROM telemetry_query_receipt \
                                  WHERE recorded_at >= NOW() - INTERVAL '24 hours' \
                                  GROUP BY outcome_code, privacy_level ORDER BY COUNT(*) DESC LIMIT 6";
    let telemetry_schema_sql = "SELECT privacy_level, COUNT(*) FROM telemetry_workspace_schema_cache \
                                WHERE expires_at > NOW() GROUP BY privacy_level ORDER BY COUNT(*) DESC LIMIT 6";
    let (
        links_q,
        (
            recent_audit_q,
            audit_actor_q,
            code_sec_q,
            code_sec_art_q,
            telemetry_logs_q,
            telemetry_denials_q,
            telemetry_receipts_q,
            telemetry_schema_q,
            audit_query_ms,
        ),
    ) = tokio::join!(db.query_single_readonly(&links_sql), async {
        let t3_q = Instant::now();
        let (ra, aa, cs, csa, tl, td, tr, ts) = if want_code_sec {
            let (ra, aa, cs, csa, tl, td, tr, ts) = tokio::join!(
                db.query_single_readonly(&recent_audit_sql),
                db.query_single_readonly(&audit_actor_24h_sql),
                db.query_single_readonly(code_sec_sql),
                db.query_single_readonly(code_sec_art_sql),
                db.query_single_readonly(telemetry_logs_kv_sql),
                db.query_single_readonly(telemetry_denials_sql),
                db.query_single_readonly(telemetry_receipts_sql),
                db.query_single_readonly(telemetry_schema_sql),
            );
            (
                ra,
                aa.ok(),
                cs.ok(),
                csa.ok(),
                tl.ok(),
                td.ok(),
                tr.ok(),
                ts.ok(),
            )
        } else {
            let (ra, aa, tl, td, tr, ts) = tokio::join!(
                db.query_single_readonly(&recent_audit_sql),
                db.query_single_readonly(&audit_actor_24h_sql),
                db.query_single_readonly(telemetry_logs_kv_sql),
                db.query_single_readonly(telemetry_denials_sql),
                db.query_single_readonly(telemetry_receipts_sql),
                db.query_single_readonly(telemetry_schema_sql),
            );
            (ra, aa.ok(), None, None, tl.ok(), td.ok(), tr.ok(), ts.ok())
        };
        let q_ms = u64::try_from(t3_q.elapsed().as_millis())
            .unwrap_or(1)
            .max(1);
        (ra, aa, cs, csa, tl, td, tr, ts, q_ms)
    },);
    include!("part5_query_chat_evidence_with_for_tail.rs")
}
