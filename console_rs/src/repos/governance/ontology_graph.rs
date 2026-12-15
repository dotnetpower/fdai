//! Submodule `ontology_graph` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub async fn fetch_ontology_instances_states(db: &DbHandle) -> Value {
    let by_type_sql = "SELECT object_type, count(*) \
                       FROM ontology_resource \
                       GROUP BY 1 ORDER BY 2 DESC LIMIT 120";
    let totals_sql = "SELECT \
        (SELECT count(*) FROM ontology_object_type), \
        (SELECT count(*) FROM ontology_link_type), \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT count(*) FROM ontology_link), \
        (SELECT count(*) FROM ontology_resource r WHERE EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = r.id OR l.to_id = r.id)), \
        (SELECT count(*) FROM ontology_resource r WHERE r.object_type = 'Resource'), \
        (SELECT count(*) FROM ontology_resource r WHERE r.object_type = 'Resource' AND EXISTS (SELECT 1 FROM ontology_link l WHERE l.from_id = r.id OR l.to_id = r.id)), \
        (SELECT count(*) FROM ontology_link l WHERE NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = l.from_id) OR NOT EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = l.to_id)), \
        (SELECT COALESCE(sum(cnt - 1), 0) FROM (SELECT from_id, to_id, link_type, count(*) AS cnt FROM ontology_link GROUP BY 1, 2, 3 HAVING count(*) > 1) dup)";

    let (types_res, totals_res) = tokio::join!(
        db.query_single_readonly(by_type_sql),
        db.query_single_readonly(totals_sql),
    );
    let (Ok(tq), Ok(tot_q)) = (types_res, totals_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/instances/states",
            "postgres_unreachable",
        );
    };

    let row = tot_q.rows.first();
    let object_type_count = row.and_then(|r| cell_i64(r, 0)).unwrap_or(0).max(0);
    let link_type_count = row.and_then(|r| cell_i64(r, 1)).unwrap_or(0).max(0);
    let total_resources = row.and_then(|r| cell_i64(r, 2)).unwrap_or(0).max(0);
    let total_links = row.and_then(|r| cell_i64(r, 3)).unwrap_or(0).max(0);
    let connected_count = row.and_then(|r| cell_i64(r, 4)).unwrap_or(0).max(0);
    let azure_resource_total = row.and_then(|r| cell_i64(r, 5)).unwrap_or(0).max(0);
    let azure_resource_connected = row.and_then(|r| cell_i64(r, 6)).unwrap_or(0).max(0);
    let dangling_links = row.and_then(|r| cell_i64(r, 7)).unwrap_or(0).max(0);
    let duplicate_links = row.and_then(|r| cell_i64(r, 8)).unwrap_or(0).max(0);

    let isolated_count = (total_resources - connected_count).max(0);
    let connectivity_pct = if total_resources > 0 {
        ((connected_count as f64 / total_resources as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let azure_connectivity_pct = if azure_resource_total > 0 {
        ((azure_resource_connected as f64 / azure_resource_total as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let by_object_type: Vec<Value> = tq
        .rows
        .iter()
        .map(|r| {
            let ot = cell_str(r, 0);
            json!({
                "object_type": ot,
                "label_ko": ontology_type_label_ko(&ot),
                "count": cell_i64(r, 1).unwrap_or(0)
            })
        })
        .collect();

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "object_type_count": object_type_count,
        "link_type_count": link_type_count,
        "total_resources": total_resources,
        "total_count": total_resources,
        "total_links": total_links,
        "connected_count": connected_count,
        "isolated_count": isolated_count,
        "connectivity_pct": connectivity_pct,
        "azure_resource_total": azure_resource_total,
        "azure_resource_connected": azure_resource_connected,
        "azure_connectivity_pct": azure_connectivity_pct,
        "dangling_links": dangling_links,
        "duplicate_links": duplicate_links,
        "integrity_verified": dangling_links == 0 && duplicate_links == 0,
        "temporal_causal_hot": super::temporal_causal_hot_summary::fetch_temporal_causal_hot_summary(db).await,
        "by_object_type": by_object_type
    })
}

pub(super) fn expand_ontology_search_terms(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let mut terms: Vec<String> = vec![trimmed.to_string()];
    let low = trimmed.to_lowercase();
    const KO_ALIASES: &[(&str, &[&str])] = &[
        ("쿠버네티스", &["kubernetes", "aks", "managedclusters"]),
        ("가상 머신", &["virtualmachine", "virtual-machine", "vm"]),
        ("가상머신", &["virtualmachine", "virtual-machine", "vm"]),
        (
            "게이트웨이",
            &["gateway", "apim", "apimanagement", "natgateway"],
        ),
        ("키 볼트", &["keyvault", "key-vault", "vault"]),
        ("키볼트", &["keyvault", "key-vault", "vault"]),
        ("스토리지", &["storage", "object-storage", "blob"]),
        ("서브넷", &["subnet"]),
        (
            "네트워크",
            &["vnet", "virtualnetwork", "network", "interface", "nic"],
        ),
        (
            "보안 그룹",
            &["nsg", "networksecuritygroup", "security-group"],
        ),
        (
            "보안그룹",
            &["nsg", "networksecuritygroup", "security-group"],
        ),
        (
            "컨테이너",
            &["container", "containerapp", "registry", "acr"],
        ),
        (
            "데이터베이스",
            &["postgres", "sql", "cosmos", "mysql", "database"],
        ),
        ("리소스 그룹", &["resource-group", "resourcegroup"]),
        ("리소스그룹", &["resource-group", "resourcegroup"]),
        ("구독", &["subscription", "scope-"]),
        (
            "권한",
            &[
                "roleassignment",
                "role-assignment",
                "authorization",
                "identity",
            ],
        ),
        (
            "역할",
            &["roleassignment", "role-assignment", "authorization"],
        ),
    ];
    for (ko, ens) in KO_ALIASES {
        if low.contains(ko) {
            for &en in *ens {
                if !terms.iter().any(|t| t.eq_ignore_ascii_case(en)) {
                    terms.push(en.to_string());
                }
            }
        }
    }
    terms
}

pub async fn fetch_ontology_instances(
    db: &DbHandle,
    search: Option<&str>,
    object_type: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 100, 200);
    let off = offset.unwrap_or(0).min(100_000);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(ot) = clean_opt(object_type) {
        let q_ot = pg_quote_literal(ot);
        let pat_ot = quote_like_contains(ot);
        clauses.push(format!(
            "(object_type = {q_ot} OR COALESCE(properties->>'type','') = {q_ot} OR COALESCE(properties->>'type','') ILIKE {pat_ot} ESCAPE '\\')"
        ));
    }
    let mut free_str = String::new();
    if let Some(raw_q) = clean_opt(search) {
        let mut free_tokens: Vec<&str> = Vec::new();
        for tok in raw_q
            .split_whitespace()
            .take(crate::repos::overview::MAX_SEARCH_TOKENS)
        {
            if let Some(clause) = crate::repos::overview::parse_structured_search_token(tok) {
                clauses.push(clause);
            } else {
                free_tokens.push(tok);
            }
        }
        free_str = free_tokens.join(" ");
        for ft in &free_tokens {
            let search_terms = expand_ontology_search_terms(ft);
            if !search_terms.is_empty() {
                let mut or_parts: Vec<String> = Vec::with_capacity(search_terms.len());
                for term in &search_terms {
                    or_parts.push(crate::repos::overview::resource_freetext_clause(term));
                }
                clauses.push(format!("({})", or_parts.join(" OR ")));
            }
        }
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let rank_q = if !free_str.trim().is_empty() {
        Some(free_str.trim())
    } else {
        None
    };
    let order_sql = if let Some(q) = rank_q {
        let q_exact = pg_quote_literal(&q.to_lowercase());
        let q_prefix = pg_quote_literal(&format!(
            "{}%",
            q.to_lowercase()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        ));
        let pat_primary = quote_like_contains(q);
        format!(
            "ORDER BY \
             CASE WHEN object_type = 'Resource' THEN 0 ELSE 1 END ASC, \
             CASE \
               WHEN lower(COALESCE(properties->>'name', '')) = {q_exact} THEN 0 \
               WHEN lower(COALESCE(properties->>'name', '')) LIKE {q_prefix} ESCAPE '\\' THEN 1 \
               WHEN COALESCE(properties->>'name', '') ILIKE {pat_primary} ESCAPE '\\' THEN 2 \
               ELSE 3 \
             END ASC, \
             CASE \
               WHEN lower(COALESCE(properties->>'type', object_type)) IN ( \
                 'resource-group', 'kubernetes-cluster', 'api-gateway', 'llm-endpoint', \
                 'virtual-machine', 'postgresql-flexible', 'postgresql-server', 'postgres-server', \
                 'sql-database', 'cosmos-db', 'key-vault', 'container-app', 'container-apps' \
               ) THEN 0 \
               WHEN lower(COALESCE(properties->>'type', object_type)) IN ( \
                 'subscription', 'object-storage', 'storage-account', 'virtual-network', \
                 'firewall', 'load-balancer', 'redis-cache', 'service-bus', 'event-hub', \
                 'container-registry', 'managed-identity', 'application-gateway', 'nat-gateway' \
               ) THEN 1 \
               WHEN lower(COALESCE(properties->>'type', object_type)) LIKE '%role-assignment%' \
                 OR lower(COALESCE(properties->>'type', object_type)) LIKE '%roleassignment%' \
                 OR lower(COALESCE(properties->>'type', object_type)) LIKE '%subnet%' \
                 OR lower(COALESCE(properties->>'type', object_type)) LIKE '%dns%' \
                 OR lower(COALESCE(properties->>'type', object_type)) = 'resourcetype' \
                 OR lower(COALESCE(properties->>'type', object_type)) = 'interface' THEN 3 \
               ELSE 2 \
             END ASC, \
             (SELECT count(*) FROM ontology_link l WHERE l.from_id = ontology_resource.id OR l.to_id = ontology_resource.id) DESC, \
             COALESCE(properties->>'name', id) ASC"
        )
    } else {
        String::from(
            "ORDER BY CASE WHEN object_type = 'Resource' THEN 0 ELSE 1 END, updated_at DESC",
        )
    };
    let count_sql = format!("SELECT count(*) FROM ontology_resource {where_sql}");
    let total_all_sql = "SELECT count(*) FROM ontology_resource";
    let link_cnt_sql = "SELECT count(*) FROM ontology_link";
    let ot_cnt_sql = "SELECT count(*) FROM ontology_object_type";
    let lt_cnt_sql = "SELECT count(*) FROM ontology_link_type";
    let rel_sql = "SELECT digest FROM ontology_release ORDER BY created_at DESC LIMIT 1";
    let list_sql = format!(
        "SELECT id, object_type, COALESCE(properties->>'name', id), \
         COALESCE(properties->>'type', object_type), revision, \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(properties->>'location', ''), \
         COALESCE(properties->>'operational_state', properties->>'status', '관측됨'), \
         COALESCE(properties::text, '{{}}') \
         FROM ontology_resource {where_sql} \
         {order_sql} \
         LIMIT {lim} OFFSET {off}"
    );
    let batch = db
        .query_many_readonly(&[
            count_sql.as_str(),
            list_sql.as_str(),
            total_all_sql,
            link_cnt_sql,
            ot_cnt_sql,
            lt_cnt_sql,
            rel_sql,
        ])
        .await;
    let Ok(mut results) = batch else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/instances",
            "postgres_unreachable",
        );
    };
    if results.len() < 7 {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/instances",
            "postgres_unreachable",
        );
    }
    let rel_res = results.pop();
    let lt_res = results.pop();
    let ot_res = results.pop();
    let lnk_res = results.pop();
    let all_res = results.pop();
    let rows = results.pop().unwrap();
    let cnt = results.pop().unwrap();

    let items: Vec<Value> = rows
        .rows
        .iter()
        .map(|r| {
            let id = cell_str(r, 0);
            let obj_type = cell_str(r, 1);
            let res_type = cell_str(r, 3);
            let rev = cell_i64(r, 4);
            let updated_at = cell_str(r, 5);
            let location = cell_str(r, 6);
            let op_state = cell_str(r, 7);
            let props_val: Value =
                serde_json::from_str(&cell_str(r, 8)).unwrap_or_else(|_| json!({}));
            let display_name = resolve_ontology_display_name(&id, &obj_type, &props_val);
            let object_type_ko = ontology_type_label_ko(&obj_type);
            let (subscription, resource_group) = extract_sub_and_rg(&id, &props_val);
            let raw_tags = props_val
                .pointer("/properties/tags")
                .or_else(|| props_val.get("tags"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            let tags = crate::repos::overview::sanitize_resource_tags(&raw_tags);
            json!({
                "id": id,
                "object_type": obj_type,
                "object_type_ko": object_type_ko,
                "name": display_name,
                "display_name": display_name,
                "resource_type": res_type,
                "location": location,
                "subscription": subscription,
                "resource_group": resource_group,
                "tags": tags,
                "operational_state": op_state,
                "revision": rev,
                "updated_at": updated_at
            })
        })
        .collect();

    let total = cnt.rows.first().and_then(|r| cell_i64(r, 0));
    let fleet_total = all_res
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .or(total);
    let link_count = lnk_res.and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let object_type_count = ot_res.and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let link_type_count = lt_res.and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let ontology_release_digest = rel_res
        .and_then(|r| r.rows.first().map(|row| cell_str(row, 0)))
        .filter(|s| !s.is_empty());

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "ontology_release_digest": ontology_release_digest,
        "total": total,
        "total_count": fleet_total,
        "link_count": link_count,
        "object_type_count": object_type_count,
        "link_type_count": link_type_count,
        "limit": lim,
        "offset": off,
        "resources": items,
        "items": items
    })
}

pub(super) fn extract_key_ontology_properties(props: &Value, rt: &str) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    let push_kv = |dest: &mut Vec<Value>, k_ko: &str, k_en: &str, v: String, tone: &str| {
        let trimmed = v.trim();
        if !trimmed.is_empty() && dest.len() < 8 {
            let (masked_val, _) = mask_sensitive_text(trimmed);
            dest.push(json!({
                "key_ko": k_ko,
                "key_en": k_en,
                "value": utf8_truncate(&masked_val, 72),
                "tone": tone
            }));
        }
    };
    let inner1 = props.get("properties");
    let inner2 = inner1.and_then(|p| p.get("properties"));
    let find_str = |keys: &[&str]| -> Option<String> {
        for &k in keys {
            for container in [Some(props), inner1, inner2].into_iter().flatten() {
                if let Some(s) = container
                    .get(k)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    return Some(s.to_string());
                }
            }
        }
        None
    };
    let find_bool = |keys: &[&str]| -> Option<bool> {
        for &k in keys {
            for container in [Some(props), inner1, inner2].into_iter().flatten() {
                if let Some(b) = container.get(k).and_then(Value::as_bool) {
                    return Some(b);
                }
            }
        }
        None
    };

    let sku_val = [Some(props), inner1, inner2]
        .into_iter()
        .flatten()
        .find_map(|c| c.get("sku"))
        .and_then(|s| {
            let name = s
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty());
            let tier = s
                .get("tier")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|v| !v.is_empty());
            match (name, tier) {
                (Some(n), Some(t)) if !n.eq_ignore_ascii_case(t) => Some(format!("{n} / {t}")),
                (Some(n), _) => Some(n.to_string()),
                (None, Some(t)) => Some(t.to_string()),
                (None, None) => s
                    .as_str()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(String::from),
            }
        });
    if let Some(sku) = sku_val {
        push_kv(&mut out, "SKU / 티어", "SKU / Tier", sku, "neutral");
    }
    if let Some(kver) = find_str(&[
        "currentKubernetesVersion",
        "kubernetesVersion",
        "kubernetes_version",
        "sql_server_version",
        "engine_version",
        "os_build_version",
        "type_handler_version",
        "image_version",
        "runtime_version",
        "version",
    ]) {
        push_kv(&mut out, "런타임 버전", "Runtime Version", kver, "live");
    }
    if let Some(min_tls) = find_str(&["minimum_tls_version", "minimumTlsVersion", "minimalTlsVersion"]) {
        let is_weak = min_tls.contains("1.0") || min_tls.contains("1.1") || min_tls.eq_ignore_ascii_case("none");
        push_kv(
            &mut out,
            "최소 TLS 버전",
            "Minimum TLS",
            min_tls,
            if is_weak { "sec" } else { "live" },
        );
    }
    let priv_cl = find_bool(&["private_cluster_enabled", "enablePrivateCluster"]).or_else(|| {
        inner2
            .and_then(|p| p.pointer("/apiServerAccessProfile/enablePrivateCluster"))
            .and_then(Value::as_bool)
    });
    if let Some(priv_cl) = priv_cl {
        push_kv(
            &mut out,
            "프라이빗 클러스터",
            "Private Cluster",
            if priv_cl {
                "활성 (Private)"
            } else {
                "비활성 (공용 API)"
            }
            .to_string(),
            if priv_cl { "live" } else { "sec" },
        );
    }
    if let Some(pub_acc) = find_bool(&[
        "public_network_access_enabled",
        "public_access",
        "allowBlobPublicAccess",
    ]) {
        push_kv(
            &mut out,
            "공용 네트워크 접근",
            "Public Network Access",
            if pub_acc {
                "허용 (주의)"
            } else {
                "차단 (안전)"
            }
            .to_string(),
            if pub_acc { "sec" } else { "live" },
        );
    } else if let Some(pna) = find_str(&["publicNetworkAccess", "publicNetworkAccessForIngestion"])
    {
        let is_dis = pna.eq_ignore_ascii_case("disabled");
        push_kv(
            &mut out,
            "공용 네트워크 접근",
            "Public Network Access",
            pna,
            if is_dis { "live" } else { "sec" },
        );
    }
    if let Some(rbac) = find_bool(&["azure_rbac_enabled", "enableRBAC"]) {
        push_kv(
            &mut out,
            "Azure RBAC",
            "Azure RBAC",
            if rbac { "활성" } else { "비활성" }.to_string(),
            if rbac { "live" } else { "sre" },
        );
    }
    if let Some(ident) = find_str(&["identity_type"]) {
        push_kv(&mut out, "관리 ID 유형", "Identity Type", ident, "neutral");
    }
    if let Some(tls) = find_str(&["min_tls_version", "minimumTlsVersion"]) {
        let ok = tls.contains("1_2")
            || tls.contains("1.2")
            || tls.contains("1_3")
            || tls.contains("1.3");
        push_kv(
            &mut out,
            "최소 TLS 버전",
            "Min TLS Version",
            tls,
            if ok { "live" } else { "sec" },
        );
    }
    let np = find_str(&["network_policy", "networkPolicy", "networkPlugin"]).or_else(|| {
        inner2
            .and_then(|p| {
                p.pointer("/networkProfile/networkPlugin")
                    .or_else(|| p.pointer("/networkProfile/networkPolicy"))
            })
            .and_then(Value::as_str)
            .map(String::from)
    });
    if let Some(np) = np {
        push_kv(&mut out, "네트워크 정책", "Network Policy", np, "neutral");
    }
    if let Some(zones) = [Some(props), inner1, inner2]
        .into_iter()
        .flatten()
        .find_map(|c| c.get("zones").and_then(Value::as_array))
    {
        if !zones.is_empty() {
            push_kv(
                &mut out,
                "가용 영역 (AZ)",
                "Availability Zones",
                format!("{}개 영역", zones.len()),
                if zones.len() >= 2 { "live" } else { "sre" },
            );
        }
    }
    if let Some(tags) = [Some(props), inner1, inner2]
        .into_iter()
        .flatten()
        .find_map(|c| c.get("tags").and_then(Value::as_object))
    {
        if let Some(owner) = tags
            .get("owner")
            .or_else(|| tags.get("Owner"))
            .and_then(Value::as_str)
        {
            push_kv(
                &mut out,
                "소유자 태그",
                "Owner Tag",
                owner.to_string(),
                "neutral",
            );
        }
        if let Some(env) = tags
            .get("environment")
            .or_else(|| tags.get("env"))
            .and_then(Value::as_str)
        {
            push_kv(
                &mut out,
                "환경 태그",
                "Environment",
                env.to_string(),
                "neutral",
            );
        }
    }
    if out.is_empty() {
        let low = rt.to_ascii_lowercase();
        if let Some(loc) = find_str(&["location", "region"]) {
            push_kv(&mut out, "리전", "Location", loc, "neutral");
        }
        if !low.is_empty() {
            push_kv(
                &mut out,
                "원본 타입",
                "Provider Type",
                rt.to_string(),
                "neutral",
            );
        }
    }
    out
}

pub(super) fn extract_recorded_state_3axis(
    props: &Value,
    updated_at_secs: u64,
    source_identity: &str,
) -> Value {
    let inner1 = props.get("properties");
    let inner2 = inner1.and_then(|p| p.get("properties"));
    let pick = |keys: &[&str]| -> Option<String> {
        for &k in keys {
            for container in [Some(props), inner1, inner2].into_iter().flatten() {
                if let Some(val) = container.get(k) {
                    if let Some(s) = val.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        return Some(s.to_string());
                    }
                    if let Some(code) = val
                        .get("code")
                        .or_else(|| val.get("status"))
                        .or_else(|| val.get("state"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        return Some(code.to_string());
                    }
                }
            }
        }
        None
    };
    let op_state = pick(&["operational_state", "powerState", "power_state"]);
    let avail_state = pick(&[
        "availability_state",
        "availabilityState",
        "healthState",
        "health_state",
    ]);
    let prov_state = pick(&["provisioning_state", "provisioningState", "status", "state"]);
    let op_has = op_state.is_some();
    let av_has = avail_state.is_some();
    let pr_has = prov_state.is_some();
    let now_secs = now_unix_secs();
    let freshness_seconds = if updated_at_secs > 0 {
        Some(now_secs.saturating_sub(updated_at_secs))
    } else {
        None
    };
    let stale = freshness_seconds.is_some_and(|s| s > 3600);
    json!({
        "operational": {
            "value": op_state,
            "reason": if op_has { Value::Null } else { json!("provider_operational_state_not_exposed") }
        },
        "availability": {
            "value": avail_state,
            "reason": if av_has { Value::Null } else { json!("provider_availability_state_not_exposed") }
        },
        "provisioning": {
            "value": prov_state,
            "reason": if pr_has { Value::Null } else { json!("provider_provisioning_state_not_exposed") }
        },
        "observed_at": format_unix_secs_iso(updated_at_secs),
        "freshness_seconds": freshness_seconds,
        "stale": stale,
        "evidence_lane": "observed",
        "source_identity": if source_identity.trim().is_empty() { "fdai.pantheon.huginn" } else { source_identity },
        "execution_authority": false
    })
}

pub(super) fn resolve_applicable_actions_for_resource_type(rt: &str) -> Vec<Value> {
    let low = rt.to_ascii_lowercase();
    let mut actions: Vec<(&str, &str, &str)> = Vec::new();
    if low.contains("kubernetes") || low.contains("managedclusters") || low.contains("aks") {
        actions.push((
            "remediate.restrict-network-access",
            "프라이빗 클러스터·네트워크 접근 제한",
            "A3",
        ));
        actions.push((
            "remediate.enable-rbac",
            "Azure RBAC 클러스터 인가 활성화",
            "A2",
        ));
        actions.push((
            "remediate.enable-diagnostic-settings",
            "컨트롤 플레인 감사 로그 진단 설정",
            "A1",
        ));
        actions.push((
            "remediate.enable-zone-redundancy",
            "노드 풀 다중 가용 영역 확장",
            "A3",
        ));
    } else if low.contains("storage") || low.contains("object-storage") {
        actions.push((
            "remediate.disable-public-access",
            "익명 공용 Blob 접근 차단",
            "A2",
        ));
        actions.push((
            "remediate.restrict-network-access",
            "프라이빗 엔드포인트 격리 구성",
            "A3",
        ));
        actions.push((
            "remediate.set-tls-policy",
            "HTTPS 전용 · 최소 TLS 1.2 강제",
            "A2",
        ));
        actions.push((
            "remediate.enable-backup-protection",
            "Blob 소프트 삭제·버전 보호 활성화",
            "A1",
        ));
    } else if low.contains("postgres")
        || low.contains("sql")
        || low.contains("cosmos")
        || low.contains("database")
    {
        actions.push((
            "remediate.restrict-network-access",
            "데이터베이스 공용 접근 차단 · 사설 연결",
            "A3",
        ));
        actions.push((
            "remediate.set-tls-policy",
            "강제 SSL/TLS 1.2 이상 정책 적용",
            "A2",
        ));
        actions.push((
            "remediate.enable-backup-protection",
            "지역 중복 백업·PITR 보존 정책 강화",
            "A2",
        ));
    } else if low.contains("keyvault") || low.contains("secret-store") {
        actions.push((
            "remediate.enable-rbac",
            "Key Vault RBAC 권한 모델 전환",
            "A2",
        ));
        actions.push((
            "remediate.restrict-network-access",
            "방화벽·프라이빗 엔드포인트 경계 강화",
            "A3",
        ));
        actions.push((
            "remediate.enable-backup-protection",
            "일시 삭제·영구 삭제 보호(Purge Protection)",
            "A2",
        ));
    } else if low.contains("managedidentity")
        || low.contains("roleassignment")
        || low.contains("authorization")
    {
        actions.push((
            "remediate.right-size-role",
            "과도 권한 회수 · 최소 권한 역할 조정",
            "A3",
        ));
    } else if low.contains("network")
        || low.contains("nsg")
        || low.contains("vnet")
        || low.contains("subnet")
        || low.contains("firewall")
    {
        actions.push((
            "remediate.restrict-network-access",
            "고위험 인바운드 포트 차단 · NSG 경계 강화",
            "A3",
        ));
        actions.push((
            "remediate.enable-diagnostic-settings",
            "네트워크 흐름·방화벽 로그 수집 활성화",
            "A1",
        ));
    } else {
        actions.push((
            "remediate.tag-add",
            "필수 거버넌스 태그(owner/environment) 표준화",
            "A1",
        ));
        actions.push((
            "remediate.enable-diagnostic-settings",
            "진단 설정·감사 로그 수집 연결",
            "A1",
        ));
    }
    actions
        .into_iter()
        .map(|(act_id, title_ko, risk)| {
            json!({
                "action_type": act_id,
                "title_ko": title_ko,
                "risk_class": risk,
                "mode": "Shadow",
                "requires_hil_approval": true,
                "safeguards_required": 7,
                "execution_authority": false
            })
        })
        .collect()
}

pub(super) fn extract_ancestor_candidate_ids(raw: &str) -> Vec<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || !trimmed.contains('/') {
        return Vec::new();
    }
    let mut out: Vec<String> = Vec::new();
    let mut push_unique = |cand: &str| {
        let c = cand.trim().trim_end_matches('/');
        if !c.is_empty()
            && !c.eq_ignore_ascii_case(trimmed)
            && !out.iter().any(|existing| existing.eq_ignore_ascii_case(c))
        {
            out.push(c.to_string());
        }
    };

    let lower = trimmed.to_ascii_lowercase();
    if let Some(prov_idx) = lower.find("/providers/") {
        let after_prov = &trimmed[prov_idx + "/providers/".len()..];
        let segs: Vec<&str> = after_prov.split('/').filter(|s| !s.is_empty()).collect();
        if segs.len() >= 5 {
            let parent_res = format!(
                "{}/providers/{}/{}/{}",
                &trimmed[..prov_idx],
                segs[0],
                segs[1],
                segs[2]
            );
            push_unique(&parent_res);
        }
        push_unique(&trimmed[..prov_idx]);
    }

    for marker in ["/resource-group/", "/resourcegroups/"] {
        if let Some(rg_idx) = lower.find(marker) {
            let after_rg = &trimmed[rg_idx + marker.len()..];
            if let Some(rg_name) = after_rg.split('/').next().filter(|s| !s.is_empty()) {
                let rg_full = format!("{}{}{}", &trimmed[..rg_idx], marker, rg_name);
                push_unique(&rg_full);
            }
            if rg_idx > 0 {
                push_unique(&trimmed[..rg_idx]);
            }
        }
    }

    if let Some(first_slash) = trimmed.find('/') {
        let head = &trimmed[..first_slash];
        if head.to_ascii_lowercase().starts_with("scope-") {
            push_unique(head);
        }
    }

    out
}

const ONTO_PRIO_TIER4_CSV: &str = "authorization.role-assignment,roleassignment,inventory.delta";
const ONTO_PRIO_TIER3_CSV: &str = "disk,network.interface,network.public-ip,network.private-dns-zone-link,network.private-dns-zone-group,compute.vm-extension,compute.vm-run-command,compute.vm-shutdown-schedule,compute.image,compute.gallery-image,compute.gallery-image-version,compute.image-gallery";
const ONTO_PRIO_TIER3_PAT_CSV: &str = "microsoft.compute/disks,networkinterfaces,publicipaddresses,virtualnetworklinks,privatednszonegroups,virtualmachines/extensions";
const ONTO_PRIO_TIER0_CSV: &str = "kubernetes-cluster,kubernetes-node-pool,compute.vm,compute.vm-scale-set,compute.container-app,compute.container-app-environment,compute.container-app-job,compute.function,app-service-plan,static-web-app,workflow.logic-app,postgresql-server,object-storage,event-hub,event-grid-topic,container-registry,ai-project,llm-endpoint,llm-model-deployment,managed-sre-agent,secret-store,api-gateway,network.load-balancer,network.firewall,communication-service,email-service,email-domain,microsoft.codesigning/codesigningaccounts";
const ONTO_PRIO_TIER0_PAT_CSV: &str = "virtualmachines,managedclusters,storageaccounts,keyvault,dbforpostgresql,sql,cosmos,redis,applicationgateways,apimanagement,frontdoor";
const ONTO_PRIO_TIER1_CSV: &str = "network.vnet,network.subnet,network.nsg,network.firewall-policy,network.nat-gateway,network.bastion-host,network.private-endpoint,network.route-table,network.dns-zone,network.private-dns-zone,network.registered-domain,log-workspace,application-insights,anomaly-alert-rule,action-group,data-collection-rule,observability.network-monitor";
const ONTO_PRIO_TIER1_PAT_CSV: &str = "virtualnetworks,subnets,networksecuritygroups,firewallpolicies,natgateways,bastionhosts,privateendpoints,routetables,dnszones,privatednszones,operationalinsights,insights/components,metricalerts,actiongroups,datacollectionrules";

pub(super) fn ontology_resource_priority_rank(rt: &str, center_is_subscription: bool) -> u8 {
    let low = rt.trim().to_ascii_lowercase();
    if ONTO_PRIO_TIER4_CSV.split(',').any(|x| x == low)
        || low.starts_with("arm.resourcechange.")
        || low.contains("role-assignment")
        || low.contains("roleassignment")
    {
        return 4;
    }
    if ONTO_PRIO_TIER3_CSV.split(',').any(|x| x == low)
        || ONTO_PRIO_TIER3_PAT_CSV.split(',').any(|p| low.contains(p))
    {
        return 3;
    }
    if center_is_subscription
        && (matches!(low.as_str(), "resource-group" | "resourcegroup")
            || low.ends_with("/resourcegroups"))
    {
        return 0;
    }
    if ONTO_PRIO_TIER0_CSV.split(',').any(|x| x == low)
        || ONTO_PRIO_TIER0_PAT_CSV.split(',').any(|p| low.contains(p))
    {
        return 0;
    }
    if ONTO_PRIO_TIER1_CSV.split(',').any(|x| x == low)
        || ONTO_PRIO_TIER1_PAT_CSV.split(',').any(|p| low.contains(p))
    {
        return 1;
    }
    2
}

pub(super) fn sql_ontology_resource_priority_case(
    type_expr: &str,
    center_is_subscription: bool,
) -> String {
    let sql_in = |csv: &str| -> String {
        csv.split(',')
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let expr = format!("lower(COALESCE({type_expr}, ''))");
    let sub_rg_clause = if center_is_subscription {
        format!("WHEN {expr} IN ('resource-group', 'resourcegroup') OR {expr} LIKE '%/resourcegroups' THEN 0 ")
    } else {
        String::new()
    };
    let t4 = sql_in(ONTO_PRIO_TIER4_CSV);
    let t3 = sql_in(ONTO_PRIO_TIER3_CSV);
    let t0 = sql_in(ONTO_PRIO_TIER0_CSV);
    let t1 = sql_in(ONTO_PRIO_TIER1_CSV);
    format!(
        "CASE \
         WHEN {expr} IN ({t4}) OR {expr} LIKE 'arm.resourcechange.%' OR {expr} LIKE '%role-assignment%' OR {expr} LIKE '%roleassignment%' THEN 4 \
         WHEN {expr} IN ({t3}) OR {expr} ~ '(microsoft\\.compute/disks|networkinterfaces|publicipaddresses|virtualnetworklinks|privatednszonegroups|virtualmachines/extensions)' THEN 3 \
         {sub_rg_clause}\
         WHEN {expr} IN ({t0}) OR {expr} ~ '(virtualmachines|managedclusters|storageaccounts|keyvault|dbforpostgresql|sql|cosmos|redis|applicationgateways|apimanagement|frontdoor)' THEN 0 \
         WHEN {expr} IN ({t1}) OR {expr} ~ '(virtualnetworks|subnets|networksecuritygroups|firewallpolicies|natgateways|bastionhosts|privateendpoints|routetables|dnszones|privatednszones|operationalinsights|insights/components|metricalerts|actiongroups|datacollectionrules)' THEN 1 \
         WHEN {expr} IN ('resource-group', 'resourcegroup', 'subscription', 'managed-identity', 'managed-certificate') OR {expr} ~ '(userassignedidentities|managedidentities|resourcegroups|subscriptions)' THEN 2 \
         ELSE 2 END"
    )
}

pub async fn fetch_ontology_instances_explore(
    db: &DbHandle,
    root: Option<&str>,
    depth: Option<usize>,
    limit: Option<usize>,
) -> Value {
    let max_depth = depth.unwrap_or(2).clamp(1, 3);
    let lim = clamp_limit(limit, 80, 200);

    let default_hub_prio_sql = sql_ontology_resource_priority_case(
        "COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type, '')",
        false,
    );
    let default_hub_root_sql = format!(
        "SELECT r.id, r.object_type, COALESCE(r.properties->>'name', r.id), \
         COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type), r.revision \
         FROM ontology_resource r \
         LEFT JOIN ontology_link l ON l.from_id = r.id OR l.to_id = r.id \
         WHERE r.object_type = 'Resource' \
         GROUP BY r.id, r.object_type, r.properties, r.revision, r.updated_at \
         ORDER BY {default_hub_prio_sql} ASC, count(l.id) DESC, r.updated_at DESC \
         LIMIT 1"
    );

    let cleaned_root = clean_opt(root);
    let is_explicit_root = cleaned_root.is_some();
    let root_sql = match cleaned_root {
        Some(r) => {
            let exact = pg_quote_literal(r);
            let exact_low = pg_quote_literal(&r.to_ascii_lowercase());
            let pat = quote_like_contains(r);
            format!(
                "SELECT id, object_type, COALESCE(properties->>'name', id), \
                 COALESCE(properties->>'type', properties->>'resource_type', object_type), revision \
                 FROM ontology_resource \
                 WHERE id = {exact} OR lower(id) = {exact_low} OR COALESCE(properties->>'name','') = {exact} OR id ILIKE {pat} ESCAPE '\\' \
                 ORDER BY CASE WHEN id = {exact} THEN 0 WHEN lower(id) = {exact_low} THEN 1 WHEN COALESCE(properties->>'name','') = {exact} THEN 2 ELSE 3 END \
                 LIMIT 1"
            )
        }
        None => default_hub_root_sql.to_string(),
    };

    let hubs_sql = "SELECT r.id, COALESCE(r.properties->>'name', r.id), \
                    COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type), \
                    COALESCE(NULLIF(r.properties->>'resourceGroup',''), NULLIF(r.properties->>'resource_group',''), NULLIF(r.properties->'properties'->>'resource_group',''), ''), \
                    count(l.id) AS link_cnt, \
                    CASE \
                      WHEN lower(COALESCE(r.properties->>'type', r.properties->>'resource_type', '')) ~ '(resourcegroup|resource-group|subscription)' THEN 1 \
                      ELSE 0 \
                    END AS is_container \
                    FROM ontology_resource r \
                    LEFT JOIN ontology_link l ON l.from_id = r.id OR l.to_id = r.id \
                    WHERE r.object_type = 'Resource' \
                      AND lower(COALESCE(r.properties->>'type', r.properties->>'resource_type', '')) !~ '(roleassignment|role-assignment)' \
                    GROUP BY r.id, r.object_type, r.properties, r.updated_at \
                    ORDER BY is_container ASC, count(l.id) DESC, r.updated_at DESC \
                    LIMIT 24";

    let (root_res, hubs_res) = tokio::join!(
        db.query_single_readonly(&root_sql),
        db.query_single_readonly(hubs_sql),
    );
    let Ok(mut root_res) = root_res else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/instances/explore",
            "postgres_unreachable",
        );
    };

    let mut root_not_found = false;
    let mut resolved_reason_override: Option<&'static str> = None;
    let requested_root: Option<String> = cleaned_root.map(String::from);

    if root_res.rows.is_empty() {
        if let Some(req_root) = cleaned_root {
            let candidates = extract_ancestor_candidate_ids(req_root);
            if !candidates.is_empty() {
                let in_list = candidates
                    .iter()
                    .map(|c| pg_quote_literal(&c.to_ascii_lowercase()))
                    .collect::<Vec<_>>()
                    .join(", ");
                let mut order_cases = String::from("CASE ");
                for (idx, cand) in candidates.iter().enumerate() {
                    order_cases.push_str(&format!(
                        "WHEN lower(id) = {} THEN {} ",
                        pg_quote_literal(&cand.to_ascii_lowercase()),
                        idx
                    ));
                }
                order_cases.push_str("ELSE 999 END");
                let anc_sql = format!(
                    "SELECT id, object_type, COALESCE(properties->>'name', id), \
                     COALESCE(properties->>'type', properties->>'resource_type', object_type), revision \
                     FROM ontology_resource \
                     WHERE lower(id) IN ({in_list}) \
                     ORDER BY {order_cases} \
                     LIMIT 1"
                );
                if let Ok(anc_res) = db.query_single_readonly(&anc_sql).await {
                    if !anc_res.rows.is_empty() {
                        root_res = anc_res;
                        root_not_found = true;
                        resolved_reason_override = Some("resolved_to_ancestor");
                    }
                }
            }
            if root_res.rows.is_empty() {
                if let Ok(hub_res) = db.query_single_readonly(&default_hub_root_sql).await {
                    if !hub_res.rows.is_empty() {
                        root_res = hub_res;
                        root_not_found = true;
                        resolved_reason_override = Some("resolved_to_hub");
                    }
                }
            }
        }
    }

    let Some(root_row) = root_res.rows.first() else {
        return json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "root": root,
            "requested_root": requested_root,
            "root_not_found": is_explicit_root,
            "depth": max_depth,
            "nodes": [],
            "edges": [],
            "recent_activity": []
        });
    };

    let root_id = cell_str(root_row, 0);
    let root_type = cell_str(root_row, 3);
    let center_is_subscription = root_type.eq_ignore_ascii_case("subscription")
        || root_type.to_ascii_lowercase().ends_with("/subscriptions")
        || (!root_id.contains('/') && root_id.to_ascii_lowercase().starts_with("scope-"));
    let q_root = pg_quote_literal(&root_id);
    let node_prio_sql = sql_ontology_resource_priority_case(
        "COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type, '')",
        center_is_subscription,
    );

    let bfs_nodes_sql = format!(
        "WITH RECURSIVE walk(node_id, hop, path) AS ( \
            SELECT {q_root}::text, 0, ARRAY[{q_root}::text] \
            UNION ALL \
            SELECT CASE WHEN l.from_id = w.node_id THEN l.to_id ELSE l.from_id END, \
                   w.hop + 1, \
                   w.path || CASE WHEN l.from_id = w.node_id THEN l.to_id ELSE l.from_id END \
            FROM walk w \
            JOIN ontology_link l ON (l.from_id = w.node_id OR l.to_id = w.node_id) \
              AND l.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
            WHERE w.hop < {max_depth} \
              AND NOT (CASE WHEN l.from_id = w.node_id THEN l.to_id ELSE l.from_id END = ANY(w.path)) \
         ), min_hop AS ( \
            SELECT node_id, min(hop) AS hop FROM walk GROUP BY node_id \
         ), dedup AS ( \
            SELECT m.node_id, m.hop \
            FROM min_hop m \
            LEFT JOIN ontology_resource r ON r.id = m.node_id \
            ORDER BY m.hop ASC, {node_prio_sql} ASC, m.node_id ASC \
            LIMIT {lim} \
         ) \
         SELECT d.node_id, d.hop, COALESCE(r.object_type, 'Unknown'), \
                COALESCE(r.properties->>'name', d.node_id), \
                COALESCE(r.properties->>'type', r.properties->>'resource_type', r.object_type, 'Unknown'), \
                COALESCE(NULLIF(r.properties->>'location',''), NULLIF(r.properties->'properties'->>'location',''), NULLIF(r.properties->'properties'->>'region',''), ''), \
                jsonb_build_object( \
                    'name', r.properties->>'name', \
                    'type', r.properties->>'type', \
                    'resource_type', COALESCE(r.properties->>'type', r.properties->>'resource_type'), \
                    'provider_type', COALESCE(r.properties->>'provider_type', r.properties->'properties'->>'providerType'), \
                    'resource_group', COALESCE(NULLIF(r.properties->>'resource_group',''), NULLIF(r.properties->'properties'->>'resource_group',''), NULLIF(r.properties->'properties'->>'resourceGroup','')), \
                    'subscription', COALESCE(NULLIF(r.properties->>'subscription',''), NULLIF(r.properties->'properties'->>'subscriptionId','')), \
                    'location', COALESCE(NULLIF(r.properties->>'location',''), NULLIF(r.properties->'properties'->>'location','')), \
                    'operational_state', COALESCE(NULLIF(r.properties->'properties'->'properties'->'extended'->'instanceView'->'powerState'->>'code',''), NULLIF(r.properties->'properties'->'properties'->'powerState'->>'code',''), NULLIF(r.properties->'properties'->>'operational_state',''), NULLIF(r.properties->'properties'->>'state',''), NULLIF(r.properties->>'operational_state','')), \
                    'availability_state', COALESCE(NULLIF(r.properties->'properties'->>'availabilityState',''), NULLIF(r.properties->>'availability_state','')), \
                    'provisioning_state', COALESCE(NULLIF(r.properties->'properties'->'properties'->>'provisioningState',''), NULLIF(r.properties->'properties'->>'provisioningState',''), NULLIF(r.properties->'properties'->>'status',''), NULLIF(r.properties->'properties'->>'state',''), NULLIF(r.properties->>'status','')), \
                    'updated_at', to_char(r.updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                    'revision', r.revision \
                )::text \
         FROM dedup d \
         LEFT JOIN ontology_resource r ON r.id = d.node_id \
         ORDER BY d.hop ASC, {node_prio_sql} ASC, d.node_id ASC"
    );

    let act_sql = format!(
        "SELECT watermark, observation_id, mutation_kind, source_identity, \
                to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM inventory_observation_journal \
         WHERE subject_ref = {q_root} \
         ORDER BY watermark DESC LIMIT 20"
    );

    let root_props_sql = format!(
        "SELECT left(COALESCE(properties::text, '{{}}'), 65536), \
         COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0) \
         FROM ontology_resource WHERE id = {q_root} LIMIT 1"
    );

    let root_rules_sql = format!(
        "SELECT value->>'rule_ref', value->>'outcome' \
         FROM state_kv \
         WHERE key LIKE 'baseline-evaluation:outcomes:%' \
           AND (value->>'resource_ref' = {q_root} OR value->>'resource_ref' = {}) \
         LIMIT 100",
        pg_quote_literal(&cell_str(root_row, 2))
    );

    let root_findings_sql = format!(
        "SELECT rule_id, severity, state, COALESCE(details->>'observation', '') \
         FROM ontology_finding \
         WHERE resource_ref = {q_root} \
         ORDER BY detected_at DESC LIMIT 100"
    );

    let (nodes_res, act_res, root_props_res, root_rules_res, root_findings_res) = tokio::join!(
        db.query_single_readonly(&bfs_nodes_sql),
        db.query_single_readonly(&act_sql),
        db.query_single_readonly(&root_props_sql),
        db.query_single_readonly(&root_rules_sql),
        db.query_single_readonly(&root_findings_sql),
    );

    // W4-01: Query the full induced subgraph edges across ALL BFS-discovered multi-hop nodes
    // with deterministic operational link-type priority so 2-hop/3-hop nodes stay connected.
    let node_id_literals: Vec<String> = nodes_res
        .as_ref()
        .map(|r| {
            r.rows
                .iter()
                .map(|row| pg_quote_literal(&cell_str(row, 0)))
                .collect()
        })
        .unwrap_or_default();
    let edge_lim = lim.saturating_mul(4).clamp(64, 1_200);
    let peer_type_expr = format!(
        "CASE WHEN l.from_id = {q_root} THEN COALESCE(rt.properties->>'type', rt.properties->>'resource_type', rt.object_type, '') \
              WHEN l.to_id = {q_root} THEN COALESCE(rf.properties->>'type', rf.properties->>'resource_type', rf.object_type, '') \
              ELSE COALESCE(rt.properties->>'type', rt.properties->>'resource_type', rt.object_type, rf.properties->>'type', rf.properties->>'resource_type', rf.object_type, '') END"
    );
    let peer_prio_sql = sql_ontology_resource_priority_case(&peer_type_expr, center_is_subscription);
    let link_prio_sql = if center_is_subscription {
        "CASE l.link_type WHEN 'contains' THEN 0 WHEN 'attached_to' THEN 1 WHEN 'depends_on' THEN 2 WHEN 'peered_with' THEN 3 WHEN 'routes_to' THEN 4 WHEN 'authorization_targets' THEN 9 ELSE 5 END"
    } else {
        "CASE l.link_type WHEN 'attached_to' THEN 0 WHEN 'depends_on' THEN 1 WHEN 'peered_with' THEN 2 WHEN 'routes_to' THEN 3 WHEN 'contains' THEN 4 WHEN 'authorization_targets' THEN 9 ELSE 5 END"
    };
    let edges_sql = if node_id_literals.len() > 1 {
        let in_ids = node_id_literals.join(", ");
        format!(
            "SELECT l.from_id, l.to_id, l.link_type \
             FROM ontology_link l \
             LEFT JOIN ontology_resource rf ON rf.id = l.from_id \
             LEFT JOIN ontology_resource rt ON rt.id = l.to_id \
             WHERE l.from_id IN ({in_ids}) AND l.to_id IN ({in_ids}) \
               AND l.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
             ORDER BY {peer_prio_sql} ASC, {link_prio_sql} ASC, l.from_id ASC, l.to_id ASC \
             LIMIT {edge_lim}"
        )
    } else {
        format!(
            "SELECT l.from_id, l.to_id, l.link_type \
             FROM ontology_link l \
             LEFT JOIN ontology_resource rf ON rf.id = l.from_id \
             LEFT JOIN ontology_resource rt ON rt.id = l.to_id \
             WHERE (l.from_id = {q_root} OR l.to_id = {q_root}) \
               AND l.link_type NOT IN ('resource_classified_as', 'resource_type_member_of_class', 'framework_contains_control') \
             ORDER BY {peer_prio_sql} ASC, {link_prio_sql} ASC, l.from_id ASC, l.to_id ASC \
             LIMIT {edge_lim}"
        )
    };
    let edges_res = db.query_single_readonly(&edges_sql).await;

    let nodes: Vec<Value> = nodes_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    let nid = cell_str(row, 0);
                    let ot = cell_str(row, 2);
                    let rt = cell_str(row, 4);
                    let props: Value =
                        serde_json::from_str(&cell_str(row, 6)).unwrap_or_else(|_| json!({}));
                    let dname = resolve_ontology_display_name(&nid, &ot, &props);
                    let (sub, rg) = extract_sub_and_rg(&nid, &props);
                    let rt_ko = resource_type_label_ko(&rt);
                    let op_st = props.get("operational_state").and_then(Value::as_str).unwrap_or("");
                    let av_st = props.get("availability_state").and_then(Value::as_str).unwrap_or("");
                    let pr_st = props.get("provisioning_state").and_then(Value::as_str).unwrap_or("");
                    let primary_st = if !op_st.is_empty() {
                        op_st
                    } else if !av_st.is_empty() && !av_st.eq_ignore_ascii_case("unknown") {
                        av_st
                    } else {
                        pr_st
                    };
                    let upd = props.get("updated_at").and_then(Value::as_str).unwrap_or("");
                    json!({
                        "id": nid,
                        "hop": cell_i64(row, 1),
                        "object_type": ot,
                        "object_type_ko": ontology_type_label_ko(&ot),
                        "name": dname,
                        "display_name": dname,
                        "resource_type": rt,
                        "resource_type_ko": if rt_ko.is_empty() { ontology_type_label_ko(&ot) } else { rt_ko },
                        "subscription": sub,
                        "resource_group": rg,
                        "location": cell_str(row, 5),
                        "status": if primary_st.is_empty() { Value::Null } else { json!(primary_st) },
                        "operational_state": if op_st.is_empty() { Value::Null } else { json!(op_st) },
                        "availability_state": if av_st.is_empty() { Value::Null } else { json!(av_st) },
                        "provisioning_state": if pr_st.is_empty() { Value::Null } else { json!(pr_st) },
                        "updated_at": upd,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let edges: Vec<Value> = edges_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "source": cell_str(row, 0),
                        "target": cell_str(row, 1),
                        "link_type": cell_str(row, 2),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let recent_activity: Vec<Value> = act_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "watermark": cell_i64(row, 0),
                        "observation_id": cell_str(row, 1),
                        "mutation_kind": cell_str(row, 2),
                        "source_identity": cell_str(row, 3),
                        "observed_at": cell_str(row, 4),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let suggested_hubs: Vec<Value> = hubs_res
        .map(|r| {
            let mut workloads: Vec<Value> = Vec::new();
            let mut containers: Vec<Value> = Vec::new();
            for row in &r.rows {
                let hid = cell_str(row, 0);
                let hname = cell_str(row, 1);
                let hrt = cell_str(row, 2);
                let hrg = cell_str(row, 3);
                let lcnt = cell_i64(row, 4).unwrap_or(0);
                let is_cont = cell_i64(row, 5).unwrap_or(0) != 0;
                let rt_ko = resource_type_label_ko(&hrt);
                let item = json!({
                    "id": hid,
                    "name": hname,
                    "resource_type": hrt,
                    "resource_type_ko": if rt_ko.is_empty() { hrt.clone() } else { rt_ko.to_string() },
                    "resource_group": if hrg.is_empty() { extract_resource_group_from_id(&hid, &json!({})) } else { hrg },
                    "link_count": lcnt,
                    "is_container": is_cont
                });
                if is_cont {
                    if containers.len() < 8 {
                        containers.push(item);
                    }
                } else if workloads.len() < 10 {
                    workloads.push(item);
                }
            }
            workloads.extend(containers);
            workloads
        })
        .unwrap_or_default();

    let (root_props_val, root_updated_secs) = root_props_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|row| {
            let p: Value = serde_json::from_str(&cell_str(&row, 0)).unwrap_or_else(|_| json!({}));
            let ts = cell_i64(&row, 1).unwrap_or(0).max(0) as u64;
            (p, ts)
        })
        .unwrap_or_else(|| (json!({}), 0));

    let latest_src = recent_activity
        .first()
        .and_then(|v| v.get("source_identity"))
        .and_then(Value::as_str)
        .unwrap_or("fdai.pantheon.huginn");
    let root_rt_str = cell_str(root_row, 3);
    let key_properties = extract_key_ontology_properties(&root_props_val, &root_rt_str);
    let recorded_state =
        extract_recorded_state_3axis(&root_props_val, root_updated_secs, latest_src);
    let applicable_actions = resolve_applicable_actions_for_resource_type(&root_rt_str);

    let mut rule_violated_cnt = 0usize;
    let mut rule_compliant_cnt = 0usize;
    let mut rule_abstained_cnt = 0usize;
    let mut violated_rules: Vec<String> = Vec::new();
    let mut rules_evaluated = false;
    let mut rules_truncated = false;
    if let Ok(fr) = root_findings_res {
        if fr.rows.len() >= 100 {
            rules_truncated = true;
        }
        for row in &fr.rows {
            let rid = cell_str(row, 0);
            let f_state = cell_str(row, 2).to_ascii_lowercase();
            if rid.is_empty() {
                continue;
            }
            rules_evaluated = true;
            if matches!(f_state.as_str(), "open" | "active" | "violated" | "failed") {
                if !violated_rules.contains(&rid) {
                    rule_violated_cnt += 1;
                    if violated_rules.len() < 12 {
                        violated_rules.push(rid);
                    }
                }
            } else if matches!(f_state.as_str(), "resolved" | "compliant" | "closed") {
                rule_compliant_cnt += 1;
            }
        }
    }
    if let Ok(rr) = root_rules_res {
        if rr.rows.len() >= 100 {
            rules_truncated = true;
        }
        for row in &rr.rows {
            let rref = cell_str(row, 0);
            let rid = rref.strip_prefix("rule:").unwrap_or(&rref).to_string();
            let outc = cell_str(row, 1).to_ascii_lowercase();
            if rid.is_empty() {
                continue;
            }
            rules_evaluated = true;
            match outc.as_str() {
                "violated" => {
                    if !violated_rules.contains(&rid) {
                        rule_violated_cnt += 1;
                        if violated_rules.len() < 12 {
                            violated_rules.push(rid);
                        }
                    }
                }
                "compliant" => rule_compliant_cnt += 1,
                "abstained" => rule_abstained_cnt += 1,
                _ => {}
            }
        }
    }
    let governance_context = json!({
        "evaluated": rules_evaluated,
        "violated_count": rule_violated_cnt,
        "compliant_count": rule_compliant_cnt,
        "abstained_count": rule_abstained_cnt,
        "violated_rules": violated_rules,
        "rules_truncated": rules_truncated,
        "execution_authority": false
    });

    let root_rt_low = root_rt_str.to_ascii_lowercase();
    let root_selection_reason = if let Some(reason) = resolved_reason_override {
        reason
    } else if is_explicit_root {
        "explicit"
    } else if root_rt_low.contains("resourcegroup")
        || root_rt_low.contains("resource-group")
        || root_rt_low.contains("subscription")
    {
        "auto_fallback_container"
    } else {
        "auto_core_workload"
    };

    let root_loc = root_props_val
        .get("location")
        .or_else(|| root_props_val.pointer("/properties/location"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let (_, root_rg) = extract_sub_and_rg(&root_id, &root_props_val);
    let root_op = recorded_state
        .pointer("/operational/value")
        .cloned()
        .unwrap_or(Value::Null);
    let root_av = recorded_state
        .pointer("/availability/value")
        .cloned()
        .unwrap_or(Value::Null);
    let root_pr = recorded_state
        .pointer("/provisioning/value")
        .cloned()
        .unwrap_or(Value::Null);
    let root_status = if !root_op.is_null() {
        root_op.clone()
    } else if !root_av.is_null() {
        root_av.clone()
    } else {
        root_pr.clone()
    };

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "depth": max_depth,
        "root_selection_reason": root_selection_reason,
        "root_not_found": root_not_found,
        "requested_root": if root_not_found { json!(requested_root) } else { Value::Null },
        "suggested_hubs": suggested_hubs,
        "key_properties": key_properties,
        "recorded_state": recorded_state,
        "governance_context": governance_context,
        "applicable_actions": applicable_actions,
        "code_security_posture": {
            "ontology_distilled": true,
            "hot_attack_paths": crate::repos::code_security_enterprise::evaluate_live_hot_ontology_security_cached(db)
                .await
                .0
                .attack_paths
                .into_iter()
                .filter(|p| p.node_chain.iter().any(|n| n.eq_ignore_ascii_case(&root_id)))
                .take(10)
                .collect::<Vec<_>>()
        },
        "execution_authority": false,
        "root": {
            "id": root_id,
            "object_type": cell_str(root_row, 1),
            "name": cell_str(root_row, 2),
            "resource_type": root_rt_str,
            "location": root_loc,
            "resource_group": root_rg,
            "status": root_status,
            "operational_state": root_op,
            "availability_state": root_av,
            "provisioning_state": root_pr,
            "revision": cell_i64(root_row, 4),
        },
        "total_nodes": nodes.len(),
        "total_edges": edges.len(),
        "nodes": nodes,
        "edges": edges,
        "recent_activity": recent_activity
    })
}

pub async fn fetch_lineage(db: &DbHandle, resource_id: Option<&str>) -> Value {
    let cleaned_rid = clean_opt(resource_id);
    let where_journal = match cleaned_rid {
        Some(rid) => {
            let exact = pg_quote_literal(rid);
            let pat = quote_like_contains(rid);
            format!("WHERE subject_ref = {exact} OR subject_ref ILIKE {pat} ESCAPE '\\'")
        }
        None => String::new(),
    };
    let journal_sql = format!(
        "SELECT watermark, observation_id, subject_ref, subject_type, mutation_kind, \
         source_identity, to_char(observed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM inventory_observation_journal {where_journal} ORDER BY watermark DESC LIMIT 80"
    );
    let journal_cnt_sql =
        format!("SELECT count(*) FROM inventory_observation_journal {where_journal}");
    let snap_sql = "SELECT id, status, source, resource_count, link_count, \
                    to_char(completed_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                    FROM inventory_snapshot ORDER BY started_at DESC LIMIT 20";
    let res_cnt_sql = "SELECT count(*) FROM ontology_resource";
    let audit_sql = match cleaned_rid {
        Some(rid) => {
            let pat = quote_like_contains(rid);
            format!(
                "SELECT seq, actor, action_kind, mode, \
                 to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM audit_log \
                 WHERE entry::text ILIKE {pat} ESCAPE '\\' \
                 ORDER BY seq DESC LIMIT 20"
            )
        }
        None => "SELECT seq, actor, action_kind, mode, \
                 to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                 FROM audit_log ORDER BY seq DESC LIMIT 20"
            .to_string(),
    };
    let audit_cnt_sql = "SELECT count(*) FROM audit_log";

    let (j_res, j_cnt_res, s_res, r_cnt_res, a_res, a_cnt_res) = tokio::join!(
        db.query_single_readonly(&journal_sql),
        db.query_single_readonly(&journal_cnt_sql),
        db.query_single_readonly(snap_sql),
        db.query_single_readonly(res_cnt_sql),
        db.query_single_readonly(&audit_sql),
        db.query_single_readonly(audit_cnt_sql),
    );
    let (Ok(j), Ok(s)) = (j_res, s_res) else {
        return db.not_measured(
            "governance",
            "/api/v4/governance/ontology/lineage",
            "postgres_unreachable",
        );
    };

    let observations: Vec<Value> = j
        .rows
        .iter()
        .map(|r| {
            json!({
                "watermark": cell_i64(r, 0),
                "observation_id": cell_str(r, 1),
                "subject_ref": cell_str(r, 2),
                "subject_type": cell_str(r, 3),
                "mutation_kind": cell_str(r, 4),
                "source_identity": cell_str(r, 5),
                "observed_at": cell_str(r, 6)
            })
        })
        .collect();

    let snapshots: Vec<Value> = s
        .rows
        .iter()
        .map(|r| {
            json!({
                "id": cell_str(r, 0),
                "status": cell_str(r, 1),
                "source": cell_str(r, 2),
                "resource_count": cell_i64(r, 3),
                "link_count": cell_i64(r, 4),
                "completed_at": cell_str(r, 5)
            })
        })
        .collect();

    let audit_events: Vec<Value> = a_res
        .map(|r| {
            r.rows
                .iter()
                .map(|row| {
                    json!({
                        "seq": cell_i64(row, 0),
                        "actor": cell_str(row, 1),
                        "action_kind": cell_str(row, 2),
                        "mode": cell_str(row, 3),
                        "created_at": cell_str(row, 4),
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let journal_total = j_cnt_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(observations.len() as i64);
    let ontology_total = r_cnt_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));
    let audit_total = a_cnt_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "resource_id": cleaned_rid,
        "observation_count": journal_total,
        "snapshot_count": snapshots.len(),
        "ontology_resource_count": ontology_total,
        "audit_event_total": audit_total,
        "stages": {
            "source": { "kind": "inventory_observation_journal", "count": journal_total },
            "snapshot": { "kind": "inventory_snapshot", "count": snapshots.len() },
            "pipeline": { "kind": "fdai_ontology_projection", "active_snapshots": snapshots.iter().filter(|x| x.get("status").and_then(Value::as_str) == Some("active")).count() },
            "ontology_instance": { "kind": "ontology_resource", "count": ontology_total },
            "audit_events": { "kind": "audit_log", "total": audit_total, "matched": audit_events.len() }
        },
        "observations": observations,
        "snapshots": snapshots,
        "audit_events": audit_events
    })
}

pub(crate) fn collection_label_ko(collection: &str) -> &'static str {
    match collection {
        "sre-runbooks" => "SRE 운영 런북",
        "arch-guides" => "아키텍처 기준서",
        "handover" => "인수인계 문서",
        _ => "운영 기준 문서",
    }
}

pub(super) fn humanize_doc_resource_ko(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    match low.as_str() {
        "compute.vm-scale-set" | "vmss" | "virtual machine scale set" => {
            "가상 머신 확장 집합 (VMSS)".into()
        }
        "compute.vm" | "virtual machine" => "가상 머신 (VM)".into(),
        "compute.container-app" | "container app" => "컨테이너 앱".into(),
        "compute.container-app-job" | "container app job" => "컨테이너 앱 작업".into(),
        "kubernetes-cluster" | "kubernetes.cluster" | "aks" => "쿠버네티스 클러스터 (AKS)".into(),
        "kubernetes.cluster.private-cluster" | "kubernetes-cluster.private-cluster" => {
            "AKS 프라이빗 클러스터".into()
        }
        "object-storage.private-endpoint.required" => "스토리지 프라이빗 엔드포인트 필수".into(),
        "cache" | "redis" | "redis-cache" => "캐시 서비스 (Redis)".into(),
        "object-storage" | "storage-account" | "storage account" => "스토리지 계정".into(),
        "secret-store" | "key-vault" | "key vault" => "키 자격 증명 모음 (Key Vault)".into(),
        "postgresql-server" | "postgresql" => "PostgreSQL 서버".into(),
        "api-gateway" | "apim" => "API 게이트웨이".into(),
        "network.vnet" | "vnet" => "가상 네트워크 (VNet)".into(),
        "network.subnet" | "subnet" => "서브넷".into(),
        "network.nsg" | "nsg" => "네트워크 보안 그룹 (NSG)".into(),
        "network.interface" | "interface" | "nic" => "네트워크 인터페이스 (NIC)".into(),
        "network.load-balancer" | "load balancer" => "부하 분산 장치".into(),
        "network.public-ip" | "public ip" => "공용 IP 주소".into(),
        "network.private-endpoint" | "private endpoint" => "프라이빗 엔드포인트".into(),
        "managed-identity" | "managed identity" => "관리 ID".into(),
        "authorization.role-assignment" | "role assignment" => "RBAC 역할 할당".into(),
        "resource-group" => "리소스 그룹".into(),
        _ => {
            if low == "*.rego"
                || low.ends_with("/*.rego")
                || (low.starts_with("policies/") && low.ends_with(".rego"))
            {
                "OPA 정책 규칙 (Rego)".into()
            } else if low.contains("vm-scale-set") || low.contains("vmss") {
                "가상 머신 확장 집합 (VMSS)".into()
            } else if low.contains("cache") || low.contains("redis") {
                "캐시 서비스".into()
            } else if low.contains("keyvault") || low.contains("secret") {
                "키 자격 증명 모음".into()
            } else if low.contains("storage") {
                "스토리지 계정".into()
            } else if low.contains("postgres") || low.contains("sql") || low.contains("database") {
                "데이터베이스".into()
            } else if low.contains("kubernetes") || low.contains("aks") {
                "쿠버네티스 클러스터".into()
            } else if low.contains("frontdoorwebapplicationfirewall") || low.contains("frontdoorwaf") {
                "Front Door WAF 정책".into()
            } else if low.contains("frontdoor") {
                "Azure Front Door".into()
            } else if low.contains("networkinterface") || low.contains("network.interface") {
                "네트워크 인터페이스 (NIC)".into()
            } else if low.contains("recoveryservices") || low == "vaults" || low.ends_with(".vaults") {
                "복구 서비스 자격 증명 모음".into()
            } else if low.contains("roleassignment") {
                "RBAC 역할 할당".into()
            } else if low.contains("outboundtraffic") {
                "아웃바운드 트래픽".into()
            } else if low.contains("license") {
                "라이선스".into()
            } else if low.contains("maps") {
                "Azure Maps 계정".into()
            } else if low.contains("current-resourcetype") || low.contains("current--resourcetype") {
                "전체 Azure 리소스".into()
            } else if low.contains("network") || low.contains("vnet") || low.contains("interface") {
                "네트워크 리소스".into()
            } else if low.contains("container") {
                "컨테이너 워크로드".into()
            } else {
                "클라우드 리소스".into()
            }
        }
    }
}

pub(crate) fn humanize_rule_title_ko(
    raw_title: &str,
    rule_id: &str,
    resource_type: &str,
) -> String {
    let trimmed = raw_title.trim();
    let has_ko = trimmed
        .chars()
        .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    let low_title = trimmed.to_ascii_lowercase();
    if has_ko
        && !low_title.starts_with("require ")
        && !low_title.starts_with("enable ")
        && !low_title.starts_with("enforce ")
        && !low_title.starts_with("disable ")
        && !low_title.starts_with("ensure ")
        && !low_title.starts_with("use ")
        && !low_title.starts_with("configure ")
    {
        return trimmed.to_string();
    }

    let id_clean = rule_id
        .replace("azure-builtin.-current--resourcetype---", "")
        .replace("azure-builtin.", "")
        .replace(['.', '_', '/'], " ")
        .replace("--", " ")
        .replace('-', " ");
    let combined = format!("{low_title} {}", id_clean.to_ascii_lowercase());
    let res_ko = humanize_doc_resource_ko(resource_type);

    if combined.contains("privileged") && combined.contains("subscription") {
        return format!("{res_ko} 구독 범위 특권 역할 할당 제한");
    }
    if combined.contains("owner") && (combined.contains("role") || combined.contains("rbac")) {
        return format!("{res_ko} 과도한 소유자(Owner) 권한 할당 통제");
    }
    if combined.contains("role assignment") || combined.contains("rbac") {
        return format!("{res_ko} 최소 권한 RBAC 역할 할당 준수");
    }
    if combined.contains("managed identity") || combined.contains("identity") {
        return format!("{res_ko} 관리 ID(Managed Identity) 기반 인증 적용");
    }
    if combined.contains("zone redundant")
        || combined.contains("zone redundancy")
        || combined.contains("availability zone")
    {
        return format!("{res_ko} 가용 영역 중복(Zone Redundancy) 구성 필수");
    }
    if combined.contains("geo redundant")
        || combined.contains("geo redundancy")
        || combined.contains("grs")
    {
        return format!("{res_ko} 지역 중복(Geo-Redundant) 백업 구성 필수");
    }
    if combined.contains("private cluster") {
        return format!("{res_ko} 프라이빗 클러스터 구성");
    }
    if combined.contains("private endpoint") || combined.contains("private link") {
        return format!("{res_ko} 프라이빗 엔드포인트 연결 구성");
    }
    if combined.contains("public network")
        || combined.contains("public access")
        || combined.contains("anonymous")
        || combined.contains("allowblobpublicaccess")
    {
        return format!("{res_ko} 공용 네트워크 · 익명 접근 차단");
    }
    if combined.contains("https")
        || combined.contains("tls")
        || combined.contains("ssl")
        || combined.contains("ftps")
    {
        return format!("{res_ko} TLS/HTTPS 암호화 전송 강제");
    }
    if combined.contains("purge protection") || combined.contains("soft delete") {
        return format!("{res_ko} 일시 삭제 · 영구 삭제 보호 활성화");
    }
    if combined.contains("backup")
        || combined.contains("pitr")
        || combined.contains("retention")
        || combined.contains("recovery")
    {
        return format!("{res_ko} 백업 · 복구 보존 정책 적용");
    }
    if combined.contains("diagnostic")
        || combined.contains("audit log")
        || combined.contains("logging")
        || combined.contains("monitor")
        || combined.contains("activity log")
    {
        return format!("{res_ko} 진단 로그 · 감사 관측성 활성화");
    }
    if combined.contains("customer managed")
        || combined.contains("cmk")
        || combined.contains("byok")
    {
        return format!("{res_ko} 고객 관리형 키(CMK) 암호화 적용");
    }
    if combined.contains("encrypt")
        || combined.contains("tde")
        || combined.contains("infrastructure encryption")
    {
        return format!("{res_ko} 저장 데이터 암호화 기준 준수");
    }
    if combined.contains("set mode") && (combined.contains("waf") || combined.contains("firewall")) {
        return format!("{res_ko} 웹 애플리케이션 방화벽(WAF) 보호 모드 설정");
    }
    if combined.contains("firewall")
        || combined.contains("waf")
        || combined.contains("nsg")
        || combined.contains("ddos")
        || combined.contains("network security")
    {
        return format!("{res_ko} 경계 방화벽 · 보안 통제");
    }
    if combined.contains("secret")
        || combined.contains("key rotation")
        || combined.contains("certificate")
        || combined.contains("expir")
        || combined.contains("credential")
        || combined.contains("shared key")
        || combined.contains("local auth")
    {
        return format!("{res_ko} 자격 증명 · 키 수명 및 로컬 인증 통제");
    }
    if combined.contains("autoscale")
        || combined.contains("capacity")
        || combined.contains("replica")
        || combined.contains("sku")
        || combined.contains("scale")
    {
        return format!("{res_ko} 탄력적 확장 · 고가용성 용량 기준");
    }
    if combined.contains("idle")
        || combined.contains("unused")
        || combined.contains("orphan")
        || combined.contains("unattached")
        || combined.contains("cost")
        || combined.contains("right size")
    {
        return format!("{res_ko} 유휴 · 미사용 리소스 비용 최적화");
    }
    if combined.contains("defender")
        || combined.contains("vulnerab")
        || combined.contains("malware")
        || combined.contains("antimalware")
        || combined.contains("threat")
    {
        return format!("{res_ko} 위협 탐지 · 취약점 보호 활성화");
    }
    if combined.contains("container")
        || combined.contains("kubernetes")
        || combined.contains("aks")
        || combined.contains("pod")
        || combined.contains("image")
        || combined.contains("root")
    {
        return format!("{res_ko} 컨테이너 · Kubernetes 런타임 보안 기준");
    }
    if combined.contains("tag") || combined.contains("naming") || combined.contains("lock") {
        return format!("{res_ko} 거버넌스 태그 · 리소스 잠금 정책");
    }

    if combined.contains("outside of the allowlist") || combined.contains("allowlist") {
        return format!("{res_ko} 허용 목록 외 리소스 생성 차단");
    }
    if combined.contains("specified resource types") || combined.contains("under specific providers") {
        return format!("{res_ko} 지정 공급자·리소스 유형 생성 제한");
    }
    if combined.contains("process data globally") {
        return format!("{res_ko} 데이터 글로벌 처리 제한");
    }
    if combined.contains("approved subnet") {
        return format!("{res_ko} 승인된 서브넷 연결 필수");
    }
    if combined.contains("extended security updates") || combined.contains("esus license") {
        return format!("{res_ko} ESU 라이선스 생성·수정 차단");
    }
    if combined.contains("only communicate with") || (combined.contains("outbound") && combined.contains("pipeline")) {
        return format!("{res_ko} 승인된 대상과의 아웃바운드 통신 제한");
    }
    if combined.contains("chosen storage redundan") || (combined.contains("storage redundan") && combined.contains("vault")) {
        return format!("{res_ko} 지정 스토리지 중복성 자격 증명 모음 제한");
    }

    let clean_raw_hint = if !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case(rule_id) {
        trimmed.trim_end_matches('.').to_string()
    } else {
        rule_id
            .rsplit('.')
            .next()
            .unwrap_or(rule_id)
            .replace('-', " ")
            .trim()
            .to_string()
    };
    let short_hint: String = clean_raw_hint.chars().take(72).collect();

    if !trimmed.is_empty() && trimmed != rule_id {
        let doc_ko = humanize_governance_doc_title_ko(trimmed, rule_id, resource_type);
        if !doc_ko.contains("운영 거버넌스 기준")
            && !doc_ko.contains("Azure 리소스 보안 및 거버넌스 구성 기준 준수")
        {
            return doc_ko;
        }
    }

    let action_ko = if combined.contains("no ")
        || combined.contains("deny")
        || combined.contains("disable")
        || combined.contains("restrict")
        || combined.contains("block")
    {
        "위험 구성 차단"
    } else if combined.contains("require")
        || combined.contains("enforce")
        || combined.contains("mandatory")
        || combined.contains("must")
    {
        "필수 준수 기준"
    } else if combined.contains("audit")
        || combined.contains("detect")
        || combined.contains("check")
    {
        "점검 · 탐지 기준"
    } else {
        "운영 기준"
    };
    if short_hint.is_empty() {
        format!("{res_ko} {action_ko}")
    } else {
        format!("{res_ko} {action_ko} · {short_hint}")
    }
}

pub(super) fn rule_title_needs_korean_enrichment(title: &str, rule_id: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(rule_id.trim()) {
        return true;
    }
    let has_ko = trimmed
        .chars()
        .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    !has_ko
}

#[derive(Clone, Default)]
pub(super) struct DbRuleMeta {
    pub(super) title_ko: String,
    pub(super) title_en: String,
    pub(super) description_ko: String,
    pub(super) resource_type: String,
    pub(super) category: String,
    pub(super) severity: String,
    pub(super) remediation_action: String,
    pub(super) remediation_template_ref: String,
    pub(super) check_ref: String,
    pub(super) evaluated_properties: String,
    pub(super) trigger_signals: String,
    pub(super) source_url: String,
    pub(super) params: Value,
}
