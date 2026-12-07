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
        || prompt_lc_plan.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "hil");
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
        || prompt_lc_plan.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| matches!(w, "rps" | "rtt" | "tps"))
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
        "관계", "계통", "연결", "토폴로지", "그래프", "의존", "종속", "영향 범위", "피어링",
        "네트워크 토폴로지", "네트워크 구조", "네트워크 영향", "서브넷", "고립", "단절", "원인 분석",
    ]
    .iter()
    .any(|k| prompt.contains(k))
        || [
            "topology", "graph", "lineage", "relationship", "dependenc", "connected", "isolated",
            "broken link", "blast radius", "peering", "vnet", "subnet", "cidr", "/ontology",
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
        || semantic_form.is_some_and(|f| {
            !f.matched_catalog_types.is_empty() || !f.target_locations.is_empty()
        })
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
        format!("WHERE object_type = 'Resource' AND ({})", conds.join(" OR "))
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
                                    lower(split_part(id, '/', 3)) AS rg_key, \
                                    count(*) FILTER (WHERE COALESCE(properties->>'type', '') <> 'resource-group') AS child_resources \
                                FROM ontology_resource \
                                WHERE object_type = 'Resource' \
                                  AND split_part(id, '/', 2) = 'resource-group' \
                                  AND split_part(id, '/', 3) <> '' \
                                GROUP BY 1 \
                            ) \
                            SELECT \
                                COALESCE(e.id, 'rg:' || m.rg_key), \
                                COALESCE(e.rg_name, m.rg_key), \
                                COALESCE(e.location, ''), \
                                COALESCE(e.scope_id, ''), \
                                COALESCE(m.child_resources, 0), \
                                COALESCE(e.updated_at, ''), \
                                COALESCE(e.rg_state, '') \
                            FROM rg_entities e \
                            FULL OUTER JOIN rg_member_counts m ON e.rg_key = m.rg_key \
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
    let state_and_workloads_sql = "SELECT 'anomaly' AS bucket, id, \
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
                                   UNION ALL \
                                   SELECT 'workload' AS bucket, id, \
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
                                   ORDER BY prio ASC, rtype ASC, rname ASC LIMIT 220";
    let counts_and_freshness_sql = "SELECT \
                         (SELECT count(*) FROM ontology_resource), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%'), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Rule'), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'PolicyArtifact'), \
                         (SELECT count(*) FROM ontology_resource WHERE id ILIKE '%focus-cost-export%'), \
                         (SELECT count(DISTINCT object_type) FROM ontology_resource), \
                         (SELECT count(*) FROM ontology_resource WHERE EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = ontology_resource.id OR l.to_id = ontology_resource.id)), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%' AND (COALESCE(properties->>'type', '') = 'resource-group' OR (split_part(id, '/', 2) = 'resource-group' AND split_part(id, '/', 4) = ''))), \
                         COALESCE((SELECT to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM inventory_snapshot WHERE status = 'active' ORDER BY completed_at DESC LIMIT 1), ''), \
                         COALESCE((SELECT source FROM inventory_snapshot WHERE status = 'active' ORDER BY completed_at DESC LIMIT 1), ''), \
                         COALESCE((SELECT min(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM ontology_resource WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%'), ''), \
                         COALESCE((SELECT max(to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM ontology_resource WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%'), ''), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'Resource' AND id NOT LIKE 'doc:%' AND updated_at >= now() - interval '24 hours'), \
                         (SELECT count(*) FROM audit_log WHERE created_at >= now() - interval '24 hours'), \
                         (SELECT count(*) FROM operational_state_transition WHERE recorded_at >= now() - interval '24 hours'), \
                         (SELECT count(*) FROM audit_log), \
                         (SELECT max(seq) FROM audit_log), \
                         COALESCE((SELECT max(to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')) FROM audit_log), ''), \
                         (SELECT count(*) FROM conversation_outbound_delivery), \
                         (SELECT count(*) FROM llm_invocation), \
                         (SELECT count(*) FROM knowledge_chunk WHERE COALESCE((metadata->>'active')::boolean, true) = true), \
                         ((SELECT count(*) FROM document_version WHERE active = true) + (SELECT count(*) FROM ontology_resource WHERE object_type = 'EvidenceArtifact' AND id LIKE 'doc:%')), \
                         (SELECT count(*) FROM catalog_search_generation_document), \
                         (SELECT count(*) FROM ontology_resource WHERE object_type = 'FrameworkControl'), \
                         (SELECT count(*) FROM ontology_link), \
                         (SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%')";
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
            if prompt.contains("1년") || prompt.contains("작년") || prompt_lc_plan.contains("365d") || prompt_lc_plan.contains("last year") {
                "365 days"
            } else if prompt.contains("분기") || prompt.contains("90일") || prompt.contains("3개월") || prompt_lc_plan.contains("90d") || prompt_lc_plan.contains("quarter") {
                "90 days"
            } else if prompt.contains("한 달") || prompt.contains("한달") || prompt.contains("지난달") || prompt.contains("30일") || prompt_lc_plan.contains("30d") || prompt_lc_plan.contains("last month") {
                "30 days"
            } else if prompt.contains("일주일") || prompt.contains("지난주") || prompt.contains("7일") || prompt_lc_plan.contains("7d") || prompt_lc_plan.contains("last week") {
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
    let inc_sql = "SELECT correlation_id, projected_state, projected_vertical, projected_severity, \
                   COALESCE(canonical_incident_number, correlation_id), \
                   COALESCE(search_document, '') \
                   FROM operator_incident_projection \
                   WHERE valid_to_seq IS NULL \
                   ORDER BY last_seq DESC LIMIT 25";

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
    let prompt_emb_lit = pg_quote_literal(&crate::repos::governance::compute_deterministic_384_embedding(prompt));
    let (kc_where, kc_hybrid_order, dv_where, cd_where) = if rag_terms.is_empty() {
        (
            String::from("WHERE COALESCE((metadata->>'active')::boolean, true) = true"),
            format!("ORDER BY embedding <=> {prompt_emb_lit}::vector ASC, created_at DESC"),
            String::from("WHERE active = true"),
            String::new(),
        )
    } else {
        let kc_or: Vec<String> = rag_terms
            .iter()
            .take(5)
            .map(|t| {
                let pat = quote_like_contains(t);
                format!("(text ILIKE {pat} ESCAPE '\\\\' OR metadata::text ILIKE {pat} ESCAPE '\\\\' OR doc_id ILIKE {pat} ESCAPE '\\\\')")
            })
            .collect();
        let dv_or: Vec<String> = rag_terms
            .iter()
            .take(5)
            .map(|t| {
                let pat = quote_like_contains(t);
                format!("(payload::text ILIKE {pat} ESCAPE '\\\\' OR document_id::text ILIKE {pat} ESCAPE '\\\\')")
            })
            .collect();
        let cd_or: Vec<String> = rag_terms
            .iter()
            .take(5)
            .map(|t| {
                let pat = quote_like_contains(t);
                format!("(text ILIKE {pat} ESCAPE '\\\\' OR rule_id ILIKE {pat} ESCAPE '\\\\')")
            })
            .collect();
        let kc_or_expr = kc_or.join(" OR ");
        (
            String::from("WHERE COALESCE((metadata->>'active')::boolean, true) = true"),
            format!("ORDER BY CASE WHEN ({kc_or_expr}) THEN 0 ELSE 1 END, embedding <=> {prompt_emb_lit}::vector ASC, created_at DESC"),
            format!("WHERE active = true AND ({})", dv_or.join(" OR ")),
            format!("WHERE {}", cd_or.join(" OR ")),
        )
    };
    let build_rag_unified_sql = |kc_order_clause: &str| {
        format!(
            "SELECT 'knowledge_chunk' AS src, COALESCE(NULLIF(trim(doc_id), ''), chunk_id) AS doc_id, \
             COALESCE(NULLIF(trim(metadata->>'title'), ''), NULLIF(trim(metadata->>'filename'), ''), NULLIF(trim(source_ref), ''), doc_id) AS title, \
             COALESCE(NULLIF(trim(metadata->>'section'), ''), NULLIF(trim(metadata->>'heading'), ''), '') AS sec, \
             left(COALESCE(text, ''), 1200) AS body, \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts \
             FROM (SELECT * FROM knowledge_chunk {kc_where} {kc_order_clause} LIMIT 60) kc \
             UNION ALL \
             SELECT 'document_version' AS src, document_id::text AS doc_id, \
             COALESCE(NULLIF(trim(payload->>'title'), ''), NULLIF(trim(payload->>'filename'), ''), NULLIF(trim(payload->>'name'), ''), document_id::text) AS title, \
             COALESCE(NULLIF(trim(payload->>'category'), ''), state) AS sec, \
             left(COALESCE(NULLIF(trim(payload->>'content'), ''), NULLIF(trim(payload->>'text'), ''), NULLIF(trim(payload->>'summary'), ''), payload::text), 1200) AS body, \
             to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS ts \
             FROM (SELECT * FROM document_version {dv_where} ORDER BY updated_at DESC LIMIT 30) dv \
             UNION ALL \
             SELECT 'catalog_document' AS src, rule_id AS doc_id, '' AS title, COALESCE(document_kind, 'rule') AS sec, \
             left(COALESCE(text, ''), 900) AS body, '' AS ts \
             FROM (SELECT * FROM catalog_search_generation_document {cd_where} ORDER BY ordinal ASC LIMIT 60) cd"
        )
    };
    let rag_unified_sql = build_rag_unified_sql(&kc_hybrid_order);
    let rag_unified_fallback_sql = build_rag_unified_sql("ORDER BY created_at DESC");

    let (match_q, counts_q, inc_q) = tokio::join!(
        db.query_single_readonly(&match_res_sql),
        db.query_single_readonly(counts_and_freshness_sql),
        db.query_single_readonly(inc_sql),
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

    // Fingerprint-validated in-memory snapshot cache (instant invalidation on any DB resource/link/doc change)
    let snap_fingerprint = format!(
        "{resources_total}|{newest_resource_updated_at}|{knowledge_chunks_total}|{document_versions_total}|{catalog_documents_total}|{rules_total}|{links_count_fingerprint}"
    );
    let cached_hit: Option<CachedChatSnapshot> = {
        let guard = chat_snapshot_cache().read().await;
        guard
            .as_ref()
            .filter(|c| c.fingerprint == snap_fingerprint && c.cached_at.elapsed() < CHAT_SNAPSHOT_TTL)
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

    let links_meta_sql = "SELECT count(*), count(DISTINCT link_type), \
                          count(*) FILTER (WHERE NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.from_id) \
                                              OR NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = ontology_link.to_id)) \
                          FROM ontology_link";
    let was_cache_hit = cached_hit.is_some();
    let snapshot = if let Some(hit) = cached_hit {
        hit
    } else {
        let (rg_q, type_loc_q, state_wl_q, rules_q, rag_unified_q_raw, links_cnt_q) = tokio::join!(
            db.query_single_readonly(rg_inventory_sql),
            db.query_single_readonly(type_loc_sql),
            db.query_single_readonly(state_and_workloads_sql),
            db.query_single_readonly(rules_sql),
            db.query_single_readonly(&rag_unified_sql),
            db.query_single_readonly(links_meta_sql),
        );
        let rag_unified_q = match rag_unified_q_raw {
            Ok(qr) => Ok(qr),
            Err(_) => db.query_single_readonly(&rag_unified_fallback_sql).await,
        };
        let lmr = links_cnt_q
            .ok()
            .and_then(|r| r.rows.into_iter().next())
            .unwrap_or_default();
        let links_total = cell_i64(&lmr, 0).unwrap_or(0);
        let distinct_link_types = cell_i64(&lmr, 1).unwrap_or(0);
        let broken_links = cell_i64(&lmr, 2).unwrap_or(0);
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

        let rag_raw_rows: Vec<(String, String, String, String, String, String)> = rag_unified_q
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
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();

        let snap_kst = if !newest_resource_updated_at.is_empty() {
            format_iso_utc_to_kst(&newest_resource_updated_at)
        } else if !latest_audit_at.is_empty() {
            format_iso_utc_to_kst(&latest_audit_at)
        } else {
            String::from("현재 실측 스냅샷")
        };
        let cached_link_types: Vec<String> = db
            .query_single_readonly("SELECT DISTINCT link_type FROM ontology_link ORDER BY link_type ASC LIMIT 80")
            .await
            .map(|r| {
                r.rows
                    .iter()
                    .map(|row| cell_str(row, 0))
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        let built = CachedChatSnapshot {
            fingerprint: snap_fingerprint,
            cached_at: Instant::now(),
            snapshot_kst: snap_kst,
            cached_link_types,
            links_total,
            distinct_link_types,
            broken_links,
            observed_resource_groups,
            resource_type_counts,
            location_counts,
            state_anomalies,
            key_workload_states,
            security_posture,
            observed_rules,
            rag_raw_rows,
        };
        let mut guard = chat_snapshot_cache().write().await;
        *guard = Some(built.clone());
        built
    };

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
    let rag_raw_rows = if was_cache_hit && !rag_terms.is_empty() {
        let fresh_rag = match db.query_single_readonly(&rag_unified_sql).await {
            Ok(qr) => Ok(qr),
            Err(_) => db.query_single_readonly(&rag_unified_fallback_sql).await,
        };
        fresh_rag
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
                        )
                    })
                    .collect()
            })
            .unwrap_or(snapshot.rag_raw_rows)
    } else {
        snapshot.rag_raw_rows
    };

    let resource_groups_total = cell_i64(cr, 7)
        .unwrap_or(0)
        .max(i64::try_from(observed_resource_groups.len()).unwrap_or(0));
    let failed_resources_total = i64::try_from(
        state_anomalies
            .iter()
            .filter(|r| {
                let st = r.state.to_ascii_lowercase();
                st.contains("fail")
                    || st.contains("degrad")
                    || st.contains("unavail")
                    || st.contains("error")
            })
            .count(),
    )
    .unwrap_or(0);
    let stopped_or_deallocated_total = i64::try_from(
        state_anomalies
            .iter()
            .filter(|r| {
                let st = r.state.to_ascii_lowercase();
                st.contains("stop") || st.contains("dealloc") || st.contains("pause")
            })
            .count(),
    )
    .unwrap_or(0);

    let (changes_q, trans_q) = if change_prompt {
        let (cq, tq) = tokio::join!(
            db.query_single_readonly(&recent_changes_sql),
            db.query_single_readonly(recent_transitions_sql),
        );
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
        || (change_prompt && (!recent_changes.is_empty() || !newest_resource_updated_at.is_empty()))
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
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let incidents_total = i64::try_from(incidents.len()).unwrap_or(0);
    let step1_ms = u64::try_from(t1.elapsed().as_millis()).unwrap_or(1).max(1);

    // Stage 2 + Stage 3 DB queries run concurrently (Stage 3 has no dependency on Stage 2)
    let t2 = Instant::now();
    let links_limit = if deep_ontology_mode { 20 } else { 8 };
    let want_links = !form_verified_absence
        && !non_resource_ledger_only
        && !explicit_rg_requested_missing
        && !iam_prompt
        && (topology_prompt
            || (deep_ontology_mode && !hil_prompt && !rule_prompt && !audit_prompt && !cost_prompt)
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
    let audit_limit = if audit_prompt || window_sql_interval != "24 hours" { 15 } else { 5 };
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
    let telemetry_logs_kv_sql = "SELECT value::text FROM state_kv WHERE key = 'observation-campaign:source:logs' LIMIT 1";
    let telemetry_denials_sql = "SELECT disposition, COUNT(*) FROM telemetry_permission_decision_ledger \
                                 WHERE disposition IN ('deny_permanent','deny_until_ttl','deny_with_downgrade','deny_once') \
                                 GROUP BY disposition ORDER BY COUNT(*) DESC LIMIT 6";
    let telemetry_receipts_sql = "SELECT outcome_code, privacy_level, COUNT(*) \
                                  FROM telemetry_query_receipt \
                                  WHERE recorded_at >= NOW() - INTERVAL '24 hours' \
                                  GROUP BY outcome_code, privacy_level ORDER BY COUNT(*) DESC LIMIT 6";
    let telemetry_schema_sql = "SELECT privacy_level, COUNT(*) FROM telemetry_workspace_schema_cache \
                                WHERE expires_at > NOW() GROUP BY privacy_level ORDER BY COUNT(*) DESC LIMIT 6";
    let (links_q, (recent_audit_q, audit_actor_q, code_sec_q, code_sec_art_q, telemetry_logs_q, telemetry_denials_q, telemetry_receipts_q, telemetry_schema_q, audit_query_ms)) = tokio::join!(
        db.query_single_readonly(&links_sql),
        async {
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
                (ra, aa.ok(), cs.ok(), csa.ok(), tl.ok(), td.ok(), tr.ok(), ts.ok())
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
            let q_ms = u64::try_from(t3_q.elapsed().as_millis()).unwrap_or(1).max(1);
            (ra, aa, cs, csa, tl, td, tr, ts, q_ms)
        },
    );
    let telemetry_observability_summary = {
        fn sanitize_telemetry_prompt_token(raw: &str) -> String {
            raw.trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'))
                .take(48)
                .collect()
        }
        let mut parts = Vec::new();
        if let Some(tbl) = telemetry_logs_q {
            if let Some(raw) = tbl.rows.first().map(|r| cell_str(r, 0)) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                    let st = sanitize_telemetry_prompt_token(
                        v.get("status").and_then(|x| x.as_str()).unwrap_or("unknown"),
                    );
                    let cov = sanitize_telemetry_prompt_token(
                        v.get("coverage").and_then(|x| x.as_str()).unwrap_or("unknown"),
                    );
                    let rows = v.get("row_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    let errs = v.get("error_count").and_then(|x| x.as_u64()).unwrap_or(0);
                    parts.push(format!("logs_observer(status={st}, coverage={cov}, rows_30m={rows}, errors_30m={errs})"));
                }
            }
        }
        if let Some(tbl) = telemetry_schema_q {
            let s_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let lvl = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    if lvl.is_empty() || cnt <= 0 { None } else { Some(format!("{lvl}={cnt}")) }
                })
                .collect();
            if !s_parts.is_empty() {
                parts.push(format!("cached_schema_tables({})", s_parts.join(", ")));
            }
        }
        if let Some(tbl) = telemetry_denials_q {
            let d_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let disp = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let cnt = cell_i64(r, 1).unwrap_or(0);
                    if disp.is_empty() || cnt <= 0 { None } else { Some(format!("{disp}={cnt}")) }
                })
                .collect();
            if !d_parts.is_empty() {
                parts.push(format!("suppressed_operator_denials({})", d_parts.join(", ")));
            }
        }
        if let Some(tbl) = telemetry_receipts_q {
            let r_parts: Vec<String> = tbl
                .rows
                .iter()
                .filter_map(|r| {
                    let out = sanitize_telemetry_prompt_token(&cell_str(r, 0));
                    let lvl = sanitize_telemetry_prompt_token(&cell_str(r, 1));
                    let cnt = cell_i64(r, 2).unwrap_or(0);
                    if out.is_empty() || cnt <= 0 { None } else { Some(format!("{out}[{lvl}]={cnt}")) }
                })
                .collect();
            if !r_parts.is_empty() {
                parts.push(format!("query_receipts_24h({})", r_parts.join(", ")));
            }
        }
        if parts.is_empty() { None } else { Some(parts.join(" | ")) }
    };
    let audit_actor_summary_24h: Vec<(String, i64)> = audit_actor_q
        .map(|tbl| {
            tbl.rows
                .iter()
                .filter_map(|row| {
                    let act = cell_str(row, 0);
                    let cnt = cell_i64(row, 1).unwrap_or(0);
                    if act.trim().is_empty() || cnt <= 0 {
                        None
                    } else {
                        Some((act, cnt))
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let mut matched_links: Vec<ChatLinkRow> = links_q
        .ok()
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
    if matched_links.is_empty() {
        if let Ok(fb_links) = db
            .query_single_readonly(
                "SELECT link_type, from_id, to_id FROM ontology_link ORDER BY CASE link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 WHEN 'contains' THEN 9 ELSE 5 END ASC, created_at DESC LIMIT 5",
            )
            .await
        {
            matched_links = fb_links
                .rows
                .iter()
                .map(|row| ChatLinkRow {
                    link_type: cell_str(row, 0),
                    from_id: cell_str(row, 1),
                    to_id: cell_str(row, 2),
                })
                .collect();
        }
    }

    let matched_rules: Vec<String> = {
        let p_lc = prompt.to_ascii_lowercase();
        let mut ranked: Vec<(i32, &ChatRuleSummaryRow)> = observed_rules
            .iter()
            .map(|r| {
                let mut sc = 0;
                if p_lc.contains(&r.rule_id.to_ascii_lowercase()) {
                    sc += 20;
                }
                if !r.resource_type.is_empty() && p_lc.contains(&r.resource_type.to_ascii_lowercase()) {
                    sc += 8;
                }
                for kw in &keywords {
                    if r.rule_id.to_ascii_lowercase().contains(kw)
                        || r.resource_type.to_ascii_lowercase().contains(kw)
                    {
                        sc += 5;
                    }
                }
                (sc, r)
            })
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.rule_id.cmp(&b.1.rule_id)));
        ranked
            .into_iter()
            .take(8)
            .map(|(_, r)| r.rule_id.clone())
            .collect()
    };
    let step2_ms = u64::try_from(t2.elapsed().as_millis()).unwrap_or(1).max(1);

    // Stage 3: Post-process concurrently fetched audit & code-security rows
    let t3 = Instant::now();
    let recent_audits: Vec<ChatAuditRow> = recent_audit_q
        .ok()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| ChatAuditRow {
                    seq: cell_i64(row, 0).unwrap_or(0),
                    actor: cell_str(row, 1),
                    action_kind: cell_str(row, 2),
                    mode: cell_str(row, 3),
                    correlation_id: cell_str(row, 4),
                    entry_hash: cell_str(row, 5),
                    created_at: cell_str(row, 6),
                    target_resource: cell_str(row, 7),
                    rule_id: cell_str(row, 8),
                    remediation_action: cell_str(row, 9),
                    severity: cell_str(row, 10),
                })
                .collect()
        })
        .unwrap_or_default();

    let latest_audit_hash_prefix = recent_audits
        .first()
        .map(|a| hash_prefix(&a.entry_hash))
        .unwrap_or_else(|| String::from("unhashed"));

    let code_security_findings = extract_code_security_findings_stage(
        db,
        prompt,
        &keywords,
        code_sec_art_q,
        code_sec_q,
    )
    .await;

    // Stage 3c: Governance Document RAG retrieval (from consolidated UNION ALL query)
    let rag_terms = extract_bilingual_rag_terms(prompt);
    let score_doc = |title: &str, section: &str, text: &str, base_boost: i32| -> i32 {
        let title_lc = title.to_ascii_lowercase();
        let sec_lc = section.to_ascii_lowercase();
        let text_lc = text.to_ascii_lowercase();
        let mut s = 0_i32;
        for term in &rag_terms {
            if title_lc.contains(term) {
                s += 6;
            }
            if sec_lc.contains(term) {
                s += 4;
            }
            if text_lc.contains(term) {
                s += 3;
            }
        }
        if s > 0 {
            s + base_boost
        } else if rag_prompt {
            base_boost.min(4)
        } else {
            0
        }
    };

    let mut rag_candidates: Vec<ChatKnowledgeDocRow> = Vec::new();
    for (src, doc_id, raw_title, section, excerpt, updated_at) in rag_raw_rows {
        let (title, boost) = if src == "knowledge_chunk" {
            (raw_title, 10)
        } else if src == "document_version" {
            (raw_title, 8)
        } else {
            let cat_title = excerpt
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .nth(4)
                .unwrap_or(&doc_id)
                .to_string();
            (cat_title, 2)
        };
        let sc = score_doc(&title, if src == "catalog_document" { &doc_id } else { &section }, &excerpt, boost);
        if sc > 0 {
            rag_candidates.push(ChatKnowledgeDocRow {
                source_table: src,
                doc_id,
                title,
                section,
                excerpt,
                updated_at,
                score: sc,
            });
        }
    }
    rag_candidates.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.doc_id.cmp(&b.doc_id)));
    let mut seen_rag_ids: std::collections::HashSet<String> = std::collections::HashSet::new();
    let rag_documents: Vec<ChatKnowledgeDocRow> = rag_candidates
        .into_iter()
        .filter(|d| seen_rag_ids.insert(format!("{}:{}", d.source_table, d.doc_id)))
        .take(6)
        .collect();
    let step3_ms = audit_query_ms
        .saturating_add(u64::try_from(t3.elapsed().as_millis()).unwrap_or(0))
        .max(1);

    let conn_label = connectivity_pct(connected_nodes, resources_total)
        .map(|p| format!("{p:.1}%"))
        .unwrap_or_else(|| "미측정".to_string());
    let step_labels = [
        if rg_prompt {
            format!(
                "실측 스냅샷 조회: Azure 리소스 그룹 {}건 · 온톨로지 리소스 {}건(Azure {}건 · 연결률 {}) · 인시던트 {}건",
                resource_groups_total,
                resources_total,
                azure_resources_total,
                conn_label,
                incidents_total
            )
        } else if inv_prompt {
            format!(
                "실측 인벤토리 집계: Azure 리소스 {}건({}개 유형 · {}개 리소스 그룹 · 연결률 {})",
                azure_resources_total,
                resource_type_counts.len(),
                resource_groups_total,
                conn_label
            )
        } else if state_prompt {
            format!(
                "실측 리소스 상태 점검: 전체 Azure {}건 중 실패 {}건 · 중지/할당해제 {}건 · 주요 워크로드 {}건",
                azure_resources_total,
                failed_resources_total,
                stopped_or_deallocated_total,
                key_workload_states.len()
            )
        } else if change_prompt {
            format!(
                "실측 변경·신선도 조회: 최근 24시간 갱신 리소스 {}건 · 상태 전이 {}건 · 감사 {}건",
                resources_updated_24h,
                transitions_24h,
                audits_24h
            )
        } else {
            format!(
                "실측 스냅샷 조회: 온톨로지 리소스 {}건(Azure {}건 · 연결률 {}) 중 {}건 · 인시던트 {}건",
                resources_total,
                azure_resources_total,
                conn_label,
                matched_resources.len(),
                incidents_total
            )
        },
        format!(
            "온톨로지 계통 · 정책 대조: 관계 {}건(연관 {}건) · 규칙 {}개 · 정책 {}개",
            links_total,
            matched_links.len(),
            rules_total,
            policies_total
        ),
        format!(
            "감사 이력 요약: 운영 이력 {}건 무결성 검증 완료",
            audits_total
        ),
    ];

    let iql_quote_literal = |raw: &str| -> String {
        let escaped = raw.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    };
    let match_res_iql = if rg_prompt {
        "ontology_resource\n| where object_type == 'Resource' and properties.type == 'resource-group'\n| summarize resource_count = count() by name, location, state, scope_id\n| sort resource_count desc, name asc\n| limit 200"
            .to_string()
    } else if inv_prompt {
        "ontology_resource\n| where object_type == 'Resource'\n| summarize count = count() by properties.type\n| sort count desc"
            .to_string()
    } else if state_prompt {
        "ontology_resource\n| where object_type == 'Resource'\n| project name, type = properties.type, rg, location, state = properties.properties.state\n| where state matches '(stop|dealloc|fail|degrad|unavail|pause)' or type in ('postgresql-server','compute.vm','kubernetes-cluster','kubernetes-node-pool','compute.container-app','object-storage')"
            .to_string()
    } else if change_prompt {
        "ontology_resource\n| where object_type == 'Resource' and updated_at >= ago(24h)\n| summarize updated_count = count(), latest = max(updated_at) by rg, properties.type\n| sort updated_count desc"
            .to_string()
    } else if keywords.is_empty() {
        "ontology_resource\n| where object_type == 'Resource'\n| sort updated_at desc\n| limit 6"
            .to_string()
    } else {
        let conds: Vec<String> = keywords
            .iter()
            .take(4)
            .map(|kw| {
                let lit = iql_quote_literal(kw);
                format!("(name ~ {lit} or object_type ~ {lit} or id ~ {lit})")
            })
            .collect();
        format!(
            "ontology_resource\n| where {}\n| sort updated_at desc\n| limit 6",
            conds.join(" or ")
        )
    };
    let links_iql = if !matched_resources.is_empty() {
        let ids: Vec<String> = matched_resources
            .iter()
            .take(5)
            .map(|r| iql_quote_literal(&r.id))
            .collect();
        let in_list = ids.join(", ");
        format!(
            "ontology_link\n| where from_id in ({in_list}) or to_id in ({in_list})\n| sort created_at desc\n| limit 8"
        )
    } else {
        "ontology_link\n| sort created_at desc\n| limit 6".to_string()
    };

    let rbac_identity = if iam_prompt {
        query_rbac_identity_evidence(db).await
    } else {
        ChatRbacIdentityEvidence::default()
    };

    // Build honest, intent-scoped `executed_queries` ("참조한 내용") so only ledgers actually
    // relevant to the user's question appear — never dump unrelated incidents, audit logs, or
    // random ontology links onto IAM, HIL, cost, rule, or simple resource queries.
    let mut executed_queries: Vec<ChatExecutedQuery> = Vec::new();
    let effective_verified_absence = form_verified_absence
        || (matched_resources.is_empty()
            && semantic_form.is_some_and(|f| {
                f.absent_catalog_types
                    .iter()
                    .any(|t| !fdai_domain_core::chat_focus_grounding::is_non_resource_concept_label(t))
                    && f.matched_catalog_types.is_empty()
                    && !f.needs_inference
                    && !f.needs_forecast
            }));
    let is_dedicated_ledger_query = iam_prompt
        || clean_meta_prompt
        || hil_prompt
        || cost_prompt
        || rule_prompt
        || audit_prompt
        || incident_prompt
        || code_sec_prompt
        || rag_prompt
        || effective_verified_absence
        || non_azure_cloud_prompt
        || explicit_rg_requested_missing;
    let include_resource_stage = (!cost_prompt && !non_azure_cloud_prompt && !iam_prompt && !clean_meta_prompt)
        && (rg_prompt
            || inv_prompt
            || state_prompt
            || change_prompt
            || topology_prompt
            || sec_prompt
            || effective_verified_absence
            || explicit_rg_requested_missing
            || !is_dedicated_ledger_query)
        || non_azure_cloud_prompt;

    if iam_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "rbac_identity".to_string(),
            title: "구독 RBAC · 사용자 주체 원장 조회".to_string(),
            iql: None,
            sql: "SELECT principalType, principalId, roleDefinitionId, scope FROM ontology_resource WHERE properties->>'type' = 'authorization.role-assignment'".to_string(),
            row_count: usize::try_from(rbac_identity.total_role_assignments).unwrap_or(0),
            duration_ms: step3_ms,
            summary: format!(
                "역할 할당 {}건 중 User {}명({}건) · ServicePrincipal {}개({}건) · 관리 ID {}개 실측",
                rbac_identity.total_role_assignments,
                rbac_identity.user_distinct_count,
                rbac_identity.user_assignment_count,
                rbac_identity.service_principal_distinct_count,
                rbac_identity.service_principal_assignment_count,
                rbac_identity.managed_identity_resources_total
            ),
        });
    }
    if hil_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "hil_queue".to_string(),
            title: "승인 대기열(HIL) 원장 조회".to_string(),
            iql: None,
            sql: "SELECT count(*) FROM state_kv WHERE key LIKE 'hil_park:%'".to_string(),
            row_count: usize::try_from(hil_pending_total).unwrap_or(0),
            duration_ms: step1_ms,
            summary: format!("승인 대기열(HIL) 실측 {hil_pending_total}건 조회"),
        });
    }
    if cost_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "cost_telemetry".to_string(),
            title: "비용 · 실시간 지표 수집 상태 진단".to_string(),
            iql: None,
            sql: "SELECT count(*) FROM ontology_resource WHERE properties->>'type' = 'focus-cost-export'".to_string(),
            row_count: usize::try_from(focus_cost_export_count).unwrap_or(0),
            duration_ms: step1_ms,
            summary: if focus_cost_export_count > 0 {
                format!("FOCUS 비용 수집기 {focus_cost_export_count}건 실측")
            } else {
                String::from("FOCUS 비용 수집기 0건 (미측정 경계 확인 · 0원 추정 금지)")
            },
        });
    }
    if rule_prompt {
        executed_queries.push(ChatExecutedQuery {
            stage: "governance_rules".to_string(),
            title: "활성 거버넌스 규칙 · 정책 원장 조회".to_string(),
            iql: None,
            sql: "SELECT id, properties->>'resource_type', properties->>'severity' FROM ontology_resource WHERE object_type = 'Rule'".to_string(),
            row_count: observed_rules.len(),
            duration_ms: step2_ms,
            summary: format!(
                "활성 규칙 {rules_total}개 · 정책 {policies_total}개 · 프레임워크 통제 {framework_controls_total}개 실측"
            ),
        });
    }
    if include_resource_stage {
        executed_queries.push(if effective_verified_absence || non_azure_cloud_prompt || explicit_rg_requested_missing {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 · 실측 부재 검증".to_string(),
                iql: Some(match_res_iql),
                sql: match_res_sql.clone(),
                row_count: 0,
                duration_ms: step1_ms,
                summary: format!(
                    "전체 {resources_total}건(Azure {azure_resources_total}건) 스냅샷 대조 결과 직접 일치 0건 (실측 부재 확인)"
                ),
            }
        } else if rg_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 그룹 전체 조회".to_string(),
                iql: Some(match_res_iql),
                sql: rg_inventory_sql.to_string(),
                row_count: observed_resource_groups.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "실측 Azure 리소스 그룹 {resource_groups_total}건 조회 (전체 관측 리소스 {azure_resources_total}건 · 연결률 {conn_label})"
                ),
            }
        } else if inv_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 유형별 전체 집계".to_string(),
                iql: Some(match_res_iql),
                sql: type_loc_sql.to_string(),
                row_count: resource_type_counts.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "전체 Azure 리소스 {azure_resources_total}건 · {}개 유형 · {}개 리전 집계 완료",
                    resource_type_counts.len(),
                    location_counts.len()
                ),
            }
        } else if state_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 운영·전원·실패 상태 전수 조회".to_string(),
                iql: Some(match_res_iql),
                sql: state_and_workloads_sql.to_string(),
                row_count: state_anomalies.len() + key_workload_states.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "실패 {failed_resources_total}건 · 중지/할당해제 {stopped_or_deallocated_total}건 · 주요 워크로드 {}건 상태 확인",
                    key_workload_states.len()
                ),
            }
        } else if change_prompt {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 최근 24시간 변경 · 스냅샷 신선도 조회".to_string(),
                iql: Some(match_res_iql),
                sql: recent_changes_sql.to_string(),
                row_count: recent_changes.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "최근 24시간 갱신 리소스 {resources_updated_24h}건 ({}개 그룹/유형 버킷) · 상태 전이 {transitions_24h}건",
                    recent_changes.len()
                ),
            }
        } else {
            ChatExecutedQuery {
                stage: "ontology_resources".to_string(),
                title: "온톨로지 리소스 · 스냅샷 검색".to_string(),
                iql: Some(match_res_iql),
                sql: match_res_sql.clone(),
                row_count: matched_resources.len(),
                duration_ms: step1_ms,
                summary: format!(
                    "전체 {resources_total}건(Azure {azure_resources_total}건 · 연결률 {conn_label}) 중 {}건 매칭",
                    matched_resources.len()
                ),
            }
        });
    }
    if want_links && (topology_prompt || !is_dedicated_ledger_query || !matched_links.is_empty()) && !matched_links.is_empty() {
        executed_queries.push(ChatExecutedQuery {
            stage: "ontology_links".to_string(),
            title: "온톨로지 관계 · 계통 탐색".to_string(),
            iql: Some(links_iql),
            sql: links_sql.clone(),
            row_count: matched_links.len(),
            duration_ms: step2_ms,
            summary: format!(
                "전체 관계 {links_total}건 중 연관 {}건 탐색",
                matched_links.len()
            ),
        });
    }
    if incident_prompt || (!is_dedicated_ledger_query && !rg_prompt && !inv_prompt && !state_prompt && !change_prompt && !sec_prompt) {
        executed_queries.push(ChatExecutedQuery {
            stage: "incidents".to_string(),
            title: "인시던트 운영 원장 조회".to_string(),
            iql: None,
            sql: inc_sql.to_string(),
            row_count: incidents.len(),
            duration_ms: step1_ms,
            summary: format!("인시던트 {}건 조회", incidents.len()),
        });
    }
    if audit_prompt
        || (change_prompt && !rule_prompt && !hil_prompt && !cost_prompt && !iam_prompt)
        || (!is_dedicated_ledger_query && !rg_prompt && !inv_prompt && !state_prompt && !sec_prompt)
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "audit_log".to_string(),
            title: "운영 이력 · 무결성 해시 검증".to_string(),
            iql: None,
            sql: recent_audit_sql.to_string(),
            row_count: recent_audits.len(),
            duration_ms: step3_ms,
            summary: format!(
                "운영 이력 총 {audits_total}건 · 최근 {}건 무결성 검증 완료",
                recent_audits.len()
            ),
        });
    }
    if code_sec_prompt && !code_security_findings.is_empty() {
        executed_queries.push(ChatExecutedQuery {
            stage: "code_security".to_string(),
            title: "코드 보안 · CVE 스캔 원장 조회".to_string(),
            iql: None,
            sql: code_sec_sql.to_string(),
            row_count: code_security_findings.len(),
            duration_ms: step3_ms,
            summary: format!(
                "실측 코드 보안 스캔 결과 {}건 매칭",
                code_security_findings.len()
            ),
        });
    }
    if rag_prompt
        || (!is_dedicated_ledger_query
            && !state_prompt
            && !rg_prompt
            && !inv_prompt
            && !form_verified_absence
            && rag_documents.iter().any(|d| d.score >= 12))
    {
        executed_queries.push(ChatExecutedQuery {
            stage: "governance_rag".to_string(),
            title: "거버넌스 문서 · RAG 청크 검색".to_string(),
            iql: None,
            sql: rag_unified_sql.to_string(),
            row_count: rag_documents.len(),
            duration_ms: step3_ms,
            summary: format!(
                "업로드 문서 {document_versions_total}건 · RAG 청크 {knowledge_chunks_total}건 · 카탈로그 문서 {catalog_documents_total}건 중 {}건 매칭",
                rag_documents.len()
            ),
        });
    }

    Some(ChatDbEvidence {
        keywords,
        keyword_matched,
        step_labels,
        step_durations_ms: [step1_ms, step2_ms, step3_ms],
        resources_total,
        azure_resources_total,
        resource_groups_total,
        connected_nodes,
        broken_links,
        links_total,
        distinct_link_types,
        distinct_object_types,
        rules_total,
        policies_total,
        audits_total,
        incidents_total,
        hil_pending_total,
        deliveries_total,
        llm_invocations_total,
        focus_cost_export_count,
        matched_resources,
        observed_resource_groups,
        resource_type_counts,
        location_counts,
        state_anomalies,
        key_workload_states,
        failed_resources_total,
        stopped_or_deallocated_total,
        resources_updated_24h,
        audits_24h,
        transitions_24h,
        latest_snapshot_at,
        latest_snapshot_source,
        oldest_resource_updated_at,
        newest_resource_updated_at,
        recent_changes,
        recent_transitions,
        scoped_rg_name,
        scoped_rg_type_counts,
        scoped_rg_resources,
        knowledge_chunks_total,
        document_versions_total,
        catalog_documents_total,
        framework_controls_total,
        rag_documents,
        observed_rules,
        security_posture,
        matched_links,
        matched_rules,
        incidents,
        recent_audits,
        audit_actor_summary_24h,
        code_security_findings,
        rbac_identity,
        latest_audit_seq,
        latest_audit_hash_prefix,
        latest_audit_at,
        telemetry_observability_summary,
        executed_queries,
    })
}
