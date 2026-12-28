//! Submodule `catalog_documents` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::rules_evaluation::resolve_shield_outcomes;
use super::*;

pub(super) struct RuleEnrichCacheEntry {
    pub(super) fetched_at: Instant,
    pub(super) meta: Option<DbRuleMeta>,
}

pub(super) const RULE_ENRICH_CACHE_TTL_SECS: u64 = 60;
pub(super) const RULE_ENRICH_CACHE_MAX_ENTRIES: usize = 4096;

pub(super) static RULE_ENRICH_META_CACHE: OnceLock<RwLock<HashMap<String, RuleEnrichCacheEntry>>> =
    OnceLock::new();

pub(super) fn rule_enrich_cache() -> &'static RwLock<HashMap<String, RuleEnrichCacheEntry>> {
    RULE_ENRICH_META_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

pub fn invalidate_rule_enrichment_cache() {
    if let Ok(mut guard) = rule_enrich_cache().write() {
        guard.clear();
    }
    if let Ok(mut guard) = BASELINE_OUTCOMES_CACHE
        .get_or_init(|| RwLock::new(None))
        .write()
    {
        *guard = None;
    }
    invalidate_rule_overrides_cache();
}

pub async fn enrich_upstream_rules_payload(db: &DbHandle, payload: &mut Value, summary_only: bool) {
    let Some(list_key) = (if payload.get("rules").and_then(Value::as_array).is_some() {
        Some("rules")
    } else if payload.get("items").and_then(Value::as_array).is_some() {
        Some("items")
    } else {
        None
    }) else {
        return;
    };

    let rule_ids: Vec<String> = payload
        .get(list_key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    item.get("id")
                        .or_else(|| item.get("rule_id"))
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(ToOwned::to_owned)
                })
                .collect()
        })
        .unwrap_or_default();

    if rule_ids.is_empty() {
        return;
    }

    let mut db_meta: HashMap<String, DbRuleMeta> = HashMap::new();
    if db.is_configured() {
        let now = Instant::now();
        let mut missing_ids: Vec<String> = Vec::new();
        {
            if let Ok(guard) = rule_enrich_cache().read() {
                for rid in &rule_ids {
                    if db_meta.contains_key(rid) || missing_ids.iter().any(|x| x == rid) {
                        continue;
                    }
                    if find_subscription_shield_rule(rid).is_some() {
                        continue;
                    }
                    if let Some(entry) = guard.get(rid) {
                        if now.duration_since(entry.fetched_at).as_secs()
                            < RULE_ENRICH_CACHE_TTL_SECS
                        {
                            if let Some(m) = &entry.meta {
                                db_meta.insert(rid.clone(), m.clone());
                            }
                            continue;
                        }
                    }
                    if missing_ids.len() < 200 {
                        missing_ids.push(rid.clone());
                    }
                }
            }
        }
        if !missing_ids.is_empty() {
            let arr_elems = missing_ids
                .iter()
                .map(|id| pg_quote_literal(id))
                .collect::<Vec<_>>()
                .join(", ");
            let sql = format!(
                "SELECT \
                    req_k, \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'title_ko', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->>'title', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'description_ko', ''), \
                    COALESCE(NULLIF((sk.value->'details'->req_k)->>'resource_type', ''), (sk.value->'details'->req_k)->'applies_to'->'resource_types'->>0, ''), \
                    COALESCE((sk.value->'details'->req_k)->>'category', ''), \
                    COALESCE((sk.value->'details'->req_k)->>'severity', ''), \
                    COALESCE(NULLIF((sk.value->'details'->req_k)->'explanation'->'details'->>'remediation_action', ''), (sk.value->'details'->req_k)->>'remediates', ''), \
                    COALESCE((sk.value->'details'->req_k)->'remediation'->>'template_ref', ''), \
                    COALESCE((sk.value->'details'->req_k)->'check_logic'->>'reference', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'evaluated_properties', ''), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->'details'->>'trigger_signals', ''), \
                    COALESCE((sk.value->'details'->req_k)->'provenance'->>'source_url', ''), \
                    COALESCE(((sk.value->'details'->req_k)->'parameters')::text, '{{}}'), \
                    COALESCE((sk.value->'details'->req_k)->'explanation'->>'description', '') \
                 FROM state_kv sk, unnest(ARRAY[{arr_elems}]) AS req_k \
                 WHERE sk.key = 'operator-projection:governance:rules' \
                   AND (sk.value->'details' ? req_k)"
            );
            let mut fetched_map: HashMap<String, DbRuleMeta> = HashMap::new();
            if let Ok(q) = db.query_single_readonly(&sql).await {
                for row in &q.rows {
                    let rid = cell_str(row, 0);
                    if rid.is_empty() {
                        continue;
                    }
                    let params: Value =
                        serde_json::from_str(&cell_str(row, 13)).unwrap_or_else(|_| json!({}));
                    fetched_map.insert(
                        rid,
                        DbRuleMeta {
                            title_ko: cell_str(row, 1),
                            title_en: cell_str(row, 2),
                            description_ko: cell_str(row, 3),
                            description_en: cell_str(row, 14),
                            resource_type: cell_str(row, 4),
                            category: cell_str(row, 5),
                            severity: cell_str(row, 6),
                            remediation_action: cell_str(row, 7),
                            remediation_template_ref: cell_str(row, 8),
                            check_ref: cell_str(row, 9),
                            evaluated_properties: cell_str(row, 10),
                            trigger_signals: cell_str(row, 11),
                            source_url: cell_str(row, 12),
                            params,
                        },
                    );
                }
                if let Ok(mut guard) = rule_enrich_cache().write() {
                    if guard.len() > RULE_ENRICH_CACHE_MAX_ENTRIES {
                        guard.clear();
                    }
                    let stamp = Instant::now();
                    for rid in &missing_ids {
                        let found = fetched_map.get(rid).cloned();
                        if let Some(m) = &found {
                            db_meta.insert(rid.clone(), m.clone());
                        }
                        guard.insert(
                            rid.clone(),
                            RuleEnrichCacheEntry {
                                fetched_at: stamp,
                                meta: found,
                            },
                        );
                    }
                }
            }
        }
    }

    let Some(arr) = payload.get_mut(list_key).and_then(Value::as_array_mut) else {
        return;
    };

    for item in arr.iter_mut() {
        let Some(obj) = item.as_object_mut() else {
            continue;
        };
        let rule_id = obj
            .get("id")
            .or_else(|| obj.get("rule_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        if rule_id.is_empty() {
            continue;
        }

        let cur_title_ko = obj
            .get("title_ko")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_title = obj
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_title_en = obj
            .get("title_en")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_desc_ko = obj
            .get("description_ko")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let cur_summary = obj
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut resource_type = obj
            .get("resource_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let mut category = obj
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("general")
            .trim()
            .to_string();
        let mut severity = obj
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .trim()
            .to_string();

        if let Some(shield) = find_subscription_shield_rule(&rule_id) {
            if rule_title_needs_korean_enrichment(&cur_title_ko, &rule_id) {
                obj.insert(
                    "title_ko".to_string(),
                    Value::String(shield.title_ko.clone()),
                );
                obj.insert("title".to_string(), Value::String(shield.title_ko.clone()));
            }
            if cur_title_en.is_empty() && !shield.title_en.is_empty() {
                obj.insert(
                    "title_en".to_string(),
                    Value::String(shield.title_en.clone()),
                );
            }
            if cur_desc_ko.is_empty() {
                obj.insert(
                    "description_ko".to_string(),
                    Value::String(shield.description_ko.clone()),
                );
            }
            if cur_summary.is_empty() {
                obj.insert(
                    "summary".to_string(),
                    Value::String(utf8_truncate(&shield.description_ko, 180)),
                );
            }
            if obj
                .get("current_state_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert(
                    "current_state_ko".to_string(),
                    Value::String(shield.current_state_ko.clone()),
                );
            }
            if obj
                .get("recommended_config_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert(
                    "recommended_config_ko".to_string(),
                    Value::String(shield.recommended_config_ko.clone()),
                );
            }
            if obj
                .get("benefit_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert(
                    "benefit_ko".to_string(),
                    Value::String(shield.benefit_ko.clone()),
                );
            }
            if obj
                .get("verify_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert(
                    "verify_ko".to_string(),
                    Value::String(shield.verify_ko.clone()),
                );
            }
            if let Some(guidance) = rule_guidance_en(&shield.id) {
                insert_missing_guidance_en(obj, guidance.clone());
            }
            continue;
        }

        let meta = db_meta.get(&rule_id);
        if resource_type.is_empty() {
            if let Some(m) = meta {
                if !m.resource_type.is_empty() {
                    resource_type = format_rule_resource_type(&m.resource_type);
                    obj.insert(
                        "resource_type".to_string(),
                        Value::String(resource_type.clone()),
                    );
                }
            }
        }
        if resource_type.is_empty() {
            resource_type = "azure.resource".to_string();
        }
        if let Some(m) = meta {
            if category.is_empty() && !m.category.is_empty() {
                category = m.category.clone();
            }
            if severity.is_empty() && !m.severity.is_empty() {
                severity = m.severity.clone();
            }
            if cur_title_en.is_empty() && !m.title_en.is_empty() {
                obj.insert("title_en".to_string(), Value::String(m.title_en.clone()));
            }
            if obj
                .get("source_url")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
                && !m.source_url.is_empty()
            {
                obj.insert(
                    "source_url".to_string(),
                    Value::String(m.source_url.clone()),
                );
            }
            if obj
                .get("evaluated_properties")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
                && !m.evaluated_properties.is_empty()
            {
                obj.insert(
                    "evaluated_properties".to_string(),
                    Value::String(m.evaluated_properties.clone()),
                );
            }
            if obj
                .get("trigger_signals")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
                && !m.trigger_signals.is_empty()
            {
                obj.insert(
                    "trigger_signals".to_string(),
                    Value::String(m.trigger_signals.clone()),
                );
            }
        }

        let best_raw_title = if !cur_title_ko.is_empty() {
            cur_title_ko.as_str()
        } else if let Some(m) = meta.filter(|m| !m.title_ko.trim().is_empty()) {
            m.title_ko.trim()
        } else if !cur_title.is_empty() && !cur_title.eq_ignore_ascii_case(&rule_id) {
            cur_title.as_str()
        } else if let Some(m) = meta.filter(|m| !m.title_en.trim().is_empty()) {
            m.title_en.trim()
        } else {
            cur_title_en.as_str()
        };

        let is_generic_ko_title = |s: &str| -> bool {
            let t = s.trim();
            t.contains("Azure 리소스 보안 및 거버넌스 구성 기준 준수")
                || t.ends_with("운영 거버넌스 기준")
        };
        let resolved_title_en = if !cur_title_en.is_empty() {
            cur_title_en.clone()
        } else if let Some(m) = meta.filter(|m| !m.title_en.trim().is_empty()) {
            m.title_en.trim().to_string()
        } else if !cur_title.is_empty()
            && !cur_title.eq_ignore_ascii_case(&rule_id)
            && !cur_title
                .chars()
                .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
        {
            cur_title.clone()
        } else {
            String::new()
        };
        if cur_title_en.is_empty() && !resolved_title_en.is_empty() {
            obj.insert("title_en".to_string(), Value::String(resolved_title_en.clone()));
        }

        let resolved_title_ko =
            if !rule_title_needs_korean_enrichment(&cur_title_ko, &rule_id)
                && !is_generic_ko_title(&cur_title_ko)
            {
                cur_title_ko.clone()
            } else if let Some(m) = meta.filter(|m| {
                !rule_title_needs_korean_enrichment(&m.title_ko, &rule_id)
                    && !is_generic_ko_title(&m.title_ko)
            }) {
                m.title_ko.trim().to_string()
            } else {
                let raw_src = if !resolved_title_en.is_empty() {
                    resolved_title_en.as_str()
                } else {
                    best_raw_title
                };
                humanize_rule_title_ko(raw_src, &rule_id, &resource_type)
            };

        if rule_title_needs_korean_enrichment(&cur_title_ko, &rule_id)
            || is_generic_ko_title(&cur_title_ko)
        {
            obj.insert(
                "title_ko".to_string(),
                Value::String(resolved_title_ko.clone()),
            );
        }
        if rule_title_needs_korean_enrichment(&cur_title, &rule_id)
            || is_generic_ko_title(&cur_title)
        {
            obj.insert(
                "title".to_string(),
                Value::String(resolved_title_ko.clone()),
            );
        }

        let db_desc_ko = meta.map(|m| m.description_ko.trim()).unwrap_or("");
        let effective_desc_ko = if !cur_desc_ko.is_empty() {
            cur_desc_ko.clone()
        } else if !db_desc_ko.is_empty() {
            db_desc_ko.to_string()
        } else {
            String::new()
        };

        let category_ko = match category.to_ascii_lowercase().as_str() {
            "security" => "보안",
            "compliance" => "규정 준수",
            "reliability" | "resilience" => "복원력",
            "config_drift" | "change_safety" => "변경 안전",
            "cost" | "finops" => "비용",
            _ => "운영",
        };
        if summary_only {
            let short_summary = if !effective_desc_ko.is_empty() {
                utf8_truncate(&effective_desc_ko, 180)
            } else if !cur_summary.is_empty()
                && cur_summary
                    .chars()
                    .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
            {
                utf8_truncate(&cur_summary.replace("결정론적으로", "규칙 기반으로").replace("결정론", "규칙 기반"), 180)
            } else {
                format!(
                    "{} 대상 {} 자동 점검 규칙입니다.",
                    humanize_doc_resource_ko(&resource_type),
                    category_ko
                )
            };
            obj.insert("summary".to_string(), Value::String(short_summary));
            obj.insert("detail_loaded".to_string(), Value::Bool(false));
            continue;
        }

        let empty_params = json!({});
        let params_ref = meta.map(|m| &m.params).unwrap_or(&empty_params);
        let rem_action = obj
            .get("remediation_action")
            .or_else(|| obj.get("remediates"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| meta.map(|m| m.remediation_action.as_str()))
            .unwrap_or("")
            .to_string();
        let eval_props = obj
            .get("evaluated_properties")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| meta.map(|m| m.evaluated_properties.as_str()))
            .unwrap_or("")
            .to_string();
        let check_ref = meta.map(|m| m.check_ref.as_str()).unwrap_or("");
        let description_en = obj
            .get("description_en")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| meta.map(|m| m.description_en.as_str()))
            .unwrap_or("")
            .to_string();
        let guidance_en = build_rule_guidance_en(&RuleGuidanceEnInput {
            rule_id: &rule_id,
            title_en: &resolved_title_en,
            description_en: &description_en,
            resource_type: &resource_type,
            evaluated_properties: &eval_props,
            remediation_action: &rem_action,
            check_logic_ref: check_ref,
            params: params_ref,
            outcome: None,
        });
        insert_missing_guidance_en(obj, guidance_en);
        if !description_en.trim().is_empty() {
            obj.insert("description_en".to_string(), Value::String(description_en));
        }

        let need_guidance = effective_desc_ko.is_empty()
            || obj
                .get("current_state_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            || obj
                .get("recommended_config_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            || obj
                .get("benefit_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            || obj
                .get("verify_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty();

        if need_guidance {
            let rem_tpl = obj
                .get("remediation_template_ref")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| meta.map(|m| m.remediation_template_ref.as_str()))
                .unwrap_or("");
            let (cur_st, rec_cfg, ben_ko, ver_ko) = build_rule_guidance_ko(&RuleGuidanceInput {
                rule_id: &rule_id,
                title_ko: &resolved_title_ko,
                description_ko: &effective_desc_ko,
                resource_type: &resource_type,
                category: &category,
                severity: &severity,
                evaluated_properties: &eval_props,
                remediation_action: &rem_action,
                remediation_template_ref: rem_tpl,
                check_logic_ref: check_ref,
                params: params_ref,
                outcome: None,
            });
            let final_desc = if !effective_desc_ko.is_empty() {
                effective_desc_ko
            } else {
                ben_ko.clone()
            };
            if cur_desc_ko.is_empty() {
                obj.insert(
                    "description_ko".to_string(),
                    Value::String(final_desc.clone()),
                );
            }
            if cur_summary.is_empty()
                || !cur_summary
                    .chars()
                    .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
            {
                obj.insert(
                    "summary".to_string(),
                    Value::String(utf8_truncate(&final_desc, 180)),
                );
            }
            if obj
                .get("current_state_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert("current_state_ko".to_string(), Value::String(cur_st));
            }
            if obj
                .get("recommended_config_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert("recommended_config_ko".to_string(), Value::String(rec_cfg));
            }
            if obj
                .get("benefit_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert("benefit_ko".to_string(), Value::String(ben_ko));
            }
            if obj
                .get("verify_ko")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
            {
                obj.insert("verify_ko".to_string(), Value::String(ver_ko));
            }
        }
    }
    let shield_cnt = load_subscription_security_operational_rules().len() as u64;
    if let Some(root_obj) = payload.as_object_mut() {
        let summary_entry = root_obj
            .entry("summary".to_string())
            .or_insert_with(|| json!({}));
        if let Some(sum_obj) = summary_entry.as_object_mut() {
            sum_obj
                .entry("subscription_shield_total".to_string())
                .or_insert_with(|| json!(shield_cnt));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_subscription_shield_rules_fast(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
    summary_only: bool,
    injected_shield_outcomes: Option<
        &std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome>,
    >,
) -> Value {
    let lim = clamp_limit(limit, 20, 200);
    let off = offset.unwrap_or(0);
    let sub_shield_all = load_subscription_security_operational_rules();
    let sub_shield_total = sub_shield_all.len() as u64;
    let locked_mandatory_count =
        sub_shield_all.iter().filter(|r| r.locked_mandatory).count() as u64;

    let search_low = clean_opt(search).map(|s| s.to_ascii_lowercase());
    let sev_low = clean_opt(severity_filter).map(|s| s.to_ascii_lowercase());
    let locked_only = clean_opt(activation_state)
        .is_some_and(|s| s.eq_ignore_ascii_case("locked_constitutional_floor"));

    let shield_outcomes = resolve_shield_outcomes(db, injected_shield_outcomes).await;
    let detected_only = finding_facts::wants_detected(activation_state);

    let matched: Vec<&SubscriptionShieldOperationalRule> = sub_shield_all
        .iter()
        .filter(|r| {
            if detected_only
                && !finding_facts::shield_rule_detected(shield_outcomes.get(&r.signature_id))
            {
                return false;
            }
            if locked_only && !r.locked_mandatory {
                return false;
            }
            if let Some(sv) = &sev_low {
                if !r.severity.eq_ignore_ascii_case(sv) {
                    return false;
                }
            }
            if let Some(q) = &search_low {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    r.id, r.signature_id, r.title_ko, r.title_en, r.family, r.resource_type
                )
                .to_ascii_lowercase();
                if !hay.contains(q.as_str()) {
                    return false;
                }
            }
            true
        })
        .collect();

    let filtered_total = matched.len() as u64;
    let rules: Vec<Value> = matched
        .iter()
        .skip(off)
        .take(lim)
        .map(|r| {
            render_subscription_shield_rule_json(
                r,
                summary_only,
                shield_outcomes.get(&r.signature_id),
            )
        })
        .collect();
    let has_more = ((off + rules.len()) as u64) < filtered_total;

    json!({
        "measurement_status": "measured",
        "source": "subscription-security-catalog",
        "total": filtered_total,
        "filtered_total": filtered_total,
        "offset": off,
        "limit": lim,
        "has_more": has_more,
        "rules": rules,
        "summary": {
            "total": filtered_total,
            "mandatory_count": filtered_total,
            "enabled_count": filtered_total,
            "disabled_count": 0,
            "subscription_shield_total": sub_shield_total,
            "locked_mandatory_count": locked_mandatory_count
        }
    })
}

pub(crate) fn humanize_governance_doc_title_ko(
    raw_title: &str,
    rule_id: &str,
    resource_type: &str,
) -> String {
    let trimmed = raw_title.trim();
    if trimmed.is_empty() {
        return format!("{} 운영 기준", humanize_doc_resource_ko(resource_type));
    }
    let has_ko = trimmed
        .chars()
        .any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c));
    let low = trimmed.to_ascii_lowercase();
    if has_ko
        && !low.starts_with("require ")
        && !low.starts_with("enable ")
        && !low.starts_with("enforce ")
        && !low.starts_with("disable ")
        && !low.starts_with("ensure ")
        && !low.starts_with("use ")
        && !low.starts_with("configure ")
    {
        return trimmed.to_string();
    }
    let res_ko = humanize_doc_resource_ko(resource_type);
    if low.contains("zone-redundant") || low.contains("zone redundancy") {
        return format!("{res_ko} 가용 영역 중복 구성 필수");
    }
    if low.contains("geo-redundant") || low.contains("geo redundancy") {
        return format!("{res_ko} 지역 중복 백업 구성 필수");
    }
    if low.contains("private endpoint")
        || low.contains("public network access")
        || low.contains("public access")
    {
        return format!("{res_ko} 프라이빗 네트워크 접근 통제");
    }
    if low.contains("https") || low.contains("tls") {
        return format!("{res_ko} TLS/HTTPS 암호화 전송 강제");
    }
    if low.contains("managed identity") || low.contains("rbac") || low.contains("privileged") {
        return format!("{res_ko} 최소 권한 · 관리 ID 접근 통제");
    }
    if low.contains("diagnostic")
        || low.contains("logging")
        || low.contains("audit log")
        || low.contains("monitor")
    {
        return format!("{res_ko} 진단 로그 · 관측성 활성화");
    }
    if low.contains("backup") || low.contains("soft delete") || low.contains("purge protection") {
        return format!("{res_ko} 백업 · 삭제 보호 정책 적용");
    }
    if low.contains("encrypt") || low.contains("cmk") || low.contains("customer-managed") {
        return format!("{res_ko} 저장 데이터 암호화 기준");
    }
    if low.contains("autoscale") || low.contains("capacity") || low.contains("replica") {
        return format!("{res_ko} 탄력적 확장 · 가용성 기준");
    }
    if low.contains("firewall")
        || low.contains("waf")
        || low.contains("nsg")
        || low.contains("ddos")
    {
        return format!("{res_ko} 경계 보안 · 방화벽 통제 기준");
    }
    if low.contains("secret") || low.contains("key rotation") || low.contains("expir") {
        return format!("{res_ko} 자격 증명 수명·순환 정책");
    }
    let has_word = |list: &[&str]| {
        low.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| list.contains(&w))
    };
    if has_word(&["tag", "tags"]) || low.contains("naming") {
        return format!("{res_ko} 거버넌스 태그 · 명명 규칙 기준");
    }
    if has_word(&["lock", "locks"]) {
        return format!("{res_ko} 리소스 잠금 기준");
    }
    let action_ko = if low.starts_with("require ")
        || low.starts_with("enforce ")
        || low.starts_with("ensure ")
    {
        "필수 준수 기준"
    } else if low.starts_with("enable ") || low.starts_with("configure ") || low.starts_with("use ")
    {
        "권장 구성 기준"
    } else if low.starts_with("disable ")
        || low.starts_with("restrict ")
        || low.starts_with("deny ")
    {
        "위험 구성 차단 기준"
    } else if low.starts_with("audit ") || low.starts_with("detect ") {
        "감사 · 탐지 기준"
    } else {
        "운영 거버넌스 기준"
    };
    let short_rule = rule_id
        .rsplit('.')
        .next()
        .unwrap_or(rule_id)
        .replace('-', " ");
    if short_rule.is_empty() {
        format!("{res_ko} {action_ko}")
    } else {
        format!("{res_ko} {action_ko} · {short_rule}")
    }
}

pub(crate) fn humanize_trust_domain_ko(raw: &str) -> String {
    let low = raw.trim().to_ascii_lowercase();
    match low.as_str() {
        "interface" | "network.interface" | "nic" => "네트워크 인터페이스 (NIC)".into(),
        "network.vnet" | "vnet" => "가상 네트워크 (VNet)".into(),
        "network.subnet" | "subnet" => "서브넷".into(),
        "network.nsg" | "nsg" => "네트워크 보안 그룹 (NSG)".into(),
        "network.load-balancer" | "load-balancer" => "부하 분산 장치".into(),
        "network.public-ip" | "public-ip" => "공용 IP 주소".into(),
        "compute.container-app-job" | "container-app-job" => "컨테이너 앱 작업".into(),
        "compute.container-app" | "container-app" => "컨테이너 앱".into(),
        "compute.vm" | "vm" => "가상 머신 (VM)".into(),
        "compute.vm-scale-set" | "vm-scale-set" => "가상 머신 확장 집합 (VMSS)".into(),
        "object-storage" | "storage-account" => "스토리지 계정".into(),
        "secret-store" | "key-vault" => "키 자격 증명 모음".into(),
        "kubernetes-cluster" => "쿠버네티스 클러스터 (AKS)".into(),
        "api-gateway" => "API 게이트웨이".into(),
        "resource-group" => "리소스 그룹".into(),
        "authorization.role-assignment" | "role-assignment" => "RBAC 역할 할당".into(),
        "managed-identity" => "관리 ID".into(),
        _ => {
            if low.contains("measurement.control_loop") {
                "제어 루프 관측".into()
            } else {
                raw.trim().to_string()
            }
        }
    }
}

pub async fn fetch_catalog_documents(db: &DbHandle) -> Value {
    fetch_catalog_documents_filtered(db, None, None, Some(100)).await
}

pub async fn fetch_catalog_documents_filtered(
    db: &DbHandle,
    collection: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    let lim = clamp_limit(limit, 100, 200);
    let mut clauses: Vec<String> = Vec::new();
    if let Some(col) = clean_opt(collection) {
        if col != "all" {
            let pat = quote_like_contains(col);
            clauses.push(format!(
                "(document_kind ILIKE {pat} ESCAPE '\\' OR rule_id ILIKE {pat} ESCAPE '\\' OR text ILIKE {pat} ESCAPE '\\')"
            ));
        }
    }
    if let Some(q) = clean_opt(search) {
        let pat = quote_like_contains(q);
        clauses.push(format!(
            "(rule_id ILIKE {pat} ESCAPE '\\' OR text ILIKE {pat} ESCAPE '\\' OR document_kind ILIKE {pat} ESCAPE '\\')"
        ));
    }
    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };
    let sql = format!(
        "SELECT generation_id, rule_id, document_kind, ordinal, \
         left(COALESCE(text, ''), 1200), COALESCE(content_hash::text, ''), \
         COALESCE(array_length(neighbor_ids, 1), 0) \
         FROM catalog_search_generation_document {where_sql} \
         ORDER BY ordinal ASC LIMIT {lim}"
    );
    let total_sql = "SELECT count(*) FROM catalog_search_generation_document";
    let (res, total_res) = tokio::join!(
        db.query_single_readonly(&sql),
        db.query_single_readonly(total_sql),
    );
    let Ok(res) = res else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/documents",
            "postgres_unreachable",
        );
    };
    let total = total_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)))
        .unwrap_or(res.rows.len() as i64);

    let mut docs = Vec::with_capacity(res.rows.len());
    for r in &res.rows {
        let generation_id = cell_str(r, 0);
        let rule_id = cell_str(r, 1);
        let document_kind = cell_str(r, 2);
        let ordinal = cell_i64(r, 3);
        let text = cell_str(r, 4);
        let content_hash = cell_str(r, 5);
        let neighbor_count = cell_i64(r, 6).unwrap_or(0);
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect();
        let resource_type = lines.get(1).copied().unwrap_or("azure-resource");
        let category = lines.get(2).copied().unwrap_or("general");
        let severity = lines.get(3).copied().unwrap_or("medium");
        let title = lines.get(4).copied().unwrap_or(&rule_id);
        let excerpt = if lines.len() > 5 {
            lines[5..].join("\n")
        } else {
            text.clone()
        };
        let collection_name = match category {
            "reliability" | "resilience" | "operations" => "sre-runbooks",
            "security" | "governance" | "config_drift" => "arch-guides",
            _ => "handover",
        };
        let stable_id = if !rule_id.trim().is_empty() {
            format!("doc:{}", rule_id.trim())
        } else {
            let short_hash: String = content_hash.trim().chars().take(12).collect();
            if !short_hash.is_empty() {
                format!("doc:{short_hash}")
            } else {
                format!("doc-{}", ordinal.unwrap_or(0))
            }
        };
        let title_ko = humanize_governance_doc_title_ko(title, &rule_id, resource_type);
        docs.push(json!({
            "id": stable_id,
            "generation_id": generation_id,
            "rule_id": rule_id,
            "title": title_ko,
            "raw_title": title,
            "document_kind": document_kind,
            "collection": collection_name,
            "collection_label": collection_label_ko(collection_name),
            "category": category,
            "severity": severity,
            "resource_type": resource_type,
            "ordinal": ordinal,
            // The search index embeds each catalog document whole, so it is exactly one passage.
            "chunk_count": 1,
            "related_document_count": neighbor_count,
            "content_hash": content_hash.trim(),
            "excerpt": excerpt,
            "scan_status": "clean"
        }));
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "total": total,
        "documents": docs,
        "items": docs
    })
}

pub async fn fetch_rules(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    limit: Option<usize>,
) -> Value {
    fetch_rules_filtered(
        db,
        activation_state,
        search,
        None,
        None,
        None,
        None,
        limit,
        None,
    )
    .await
}

pub(super) struct BaselineRuleOutcome {
    pub(super) violated: i64,
    pub(super) compliant: i64,
    pub(super) abstained: i64,
    pub(super) sample_violated: Vec<String>,
    pub(super) sample_compliant: Vec<String>,
    pub(super) sample_abstained: Vec<String>,
    pub(super) last_updated_secs: u64,
}

#[derive(Clone, Debug)]
pub(super) struct ObservedOntologyResource {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) resource_type: String,
    pub(super) resource_type_low: String,
    pub(super) resource_group: String,
    pub(super) subscription_id: String,
}

#[derive(Clone, Debug, Default)]
pub(super) struct GovernanceOntologyIndex {
    pub(super) resources: Vec<ObservedOntologyResource>,
    pub(super) by_id: HashMap<String, usize>,
    /// Every resource type with its mask, and the position of the type of each resource in it.
    pub(super) type_index: OnceLock<(Vec<(String, u64)>, Vec<usize>)>,
    pub(super) live_props: HashMap<usize, Value>,
    pub(super) latest_updated_secs: u64,
    pub(super) db_measured: bool,
}

/// Resources read for the rules. An environment beyond this is evaluated in part.
const MAX_INDEXED_RESOURCES: usize = 20_000;
pub(super) const ONTOLOGY_INDEX_CACHE_TTL_SECS: u64 = 30;
pub(super) static ONTOLOGY_INDEX_CACHE: OnceLock<
    RwLock<Option<(u64, Instant, Arc<GovernanceOntologyIndex>)>>,
> = OnceLock::new();

pub(super) async fn load_governance_ontology_index(db: &DbHandle) -> Arc<GovernanceOntologyIndex> {
    if !db.is_configured() {
        return Arc::new(GovernanceOntologyIndex::default());
    }
    let scope_key = db.cache_scope_key();
    let cache = ONTOLOGY_INDEX_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((cached_scope, ts, idx)) = guard.as_ref() {
            if *cached_scope == scope_key && ts.elapsed().as_secs() < ONTOLOGY_INDEX_CACHE_TTL_SECS
            {
                return Arc::clone(idx);
            }
        }
    }
    let sql = format!("SELECT id, COALESCE(properties->>'name', id), \
               COALESCE(NULLIF(properties->>'type', ''), NULLIF(properties->>'resource_type', ''), object_type, ''), \
               COALESCE(properties->>'resourceGroup', ''), \
               COALESCE(EXTRACT(EPOCH FROM updated_at)::BIGINT, 0), \
               CASE WHEN lower(COALESCE(NULLIF(properties->>'type', ''), NULLIF(properties->>'resource_type', ''), '')) IN (\
                 'object-storage','secret-store','postgresql-server','kubernetes-cluster','kubernetes-node-pool',\
                 'container-registry','compute.vm','compute.function','compute.container-app',\
                 'network.nsg','network.vnet','network.load-balancer','network.public-ip',\
                 'disk','log-workspace','action-group','managed-identity','llm-endpoint'\
               ) THEN COALESCE(properties->'properties', '{{}}'::jsonb)::text ELSE '' END \
               FROM ontology_resource \
               WHERE object_type = 'Resource' \
               ORDER BY {CLUSTER_OBJECTS_LAST}, updated_at DESC, id LIMIT {MAX_INDEXED_RESOURCES}",
               CLUSTER_OBJECTS_LAST = crate::resource_index::CLUSTER_OBJECTS_LAST);
    let Ok(qr) = db.query_single_readonly(&sql).await else {
        return Arc::new(GovernanceOntologyIndex::default());
    };
    // Many resources take long enough to parse to hold up other requests on this thread.
    let shared = match tokio::task::spawn_blocking(move || index_resources(&qr.rows)).await {
        Ok(index) => Arc::new(index),
        Err(error) => std::panic::resume_unwind(error.into_panic()),
    };
    if let Ok(mut w) = cache.write() {
        *w = Some((scope_key, Instant::now(), Arc::clone(&shared)));
    }
    shared
}

fn index_resources(rows: &[Vec<Option<String>>]) -> GovernanceOntologyIndex {
    let mut fresh = GovernanceOntologyIndex {
        resources: Vec::with_capacity(rows.len()),
        by_id: HashMap::with_capacity(rows.len()),
        db_measured: true,
        ..Default::default()
    };
    for row in rows {
        let id = cell_str(row, 0);
        if id.is_empty() {
            continue;
        }
        let name = cell_str(row, 1);
        let resource_type = cell_str(row, 2);
        let resource_type_low = resource_type.trim().to_ascii_lowercase();
        let rg_prop = cell_str(row, 3);
        let updated_at_secs = cell_i64(row, 4).unwrap_or(0).max(0) as u64;
        let raw_props = cell_str(row, 5);
        if updated_at_secs > fresh.latest_updated_secs {
            fresh.latest_updated_secs = updated_at_secs;
        }
        let sub_id = extract_subscription_scope_from_id(&id, &json!({}));
        let resource_group = if !rg_prop.trim().is_empty() {
            rg_prop
        } else {
            extract_resource_group_from_id(&id, &json!({}))
        };
        let idx_pos = fresh.resources.len();
        fresh.by_id.insert(id.clone(), idx_pos);
        if !raw_props.is_empty() {
            if let Ok(parsed) = serde_json::from_str::<Value>(&raw_props) {
                fresh.live_props.insert(idx_pos, parsed);
            }
        }
        fresh.resources.push(ObservedOntologyResource {
            id,
            name,
            resource_type,
            resource_type_low,
            resource_group,
            subscription_id: sub_id,
        });
    }
    fresh
}

pub(super) fn is_high_or_critical_severity(sev: &str) -> bool {
    let low = sev.trim().to_ascii_lowercase();
    matches!(
        low.as_str(),
        "critical" | "high" | "sev1" | "sev2" | "p0" | "p1" | "긴급" | "높음"
    )
}

pub(super) fn infer_observing_agent(category: &str, source: &str) -> &'static str {
    let cat = category.trim().to_ascii_lowercase();
    let src = source.trim().to_ascii_lowercase();
    let is_security = ["subscription-shield", "msrc", "cve"].iter().any(|name| src.contains(name))
        || cat.contains("security")
        || cat.contains("보안");
    if is_security {
        "fdai.pantheon.forseti"
    } else if cat.contains("cost") || cat.contains("finops") || cat.contains("비용") {
        "fdai.pantheon.njord"
    } else if cat.contains("reliab")
        || cat.contains("resilien")
        || cat.contains("sre")
        || cat.contains("복원")
        || cat.contains("신뢰")
    {
        "fdai.pantheon.heimdall"
    } else {
        "fdai.pantheon.forseti"
    }
}

const CANON_TYPE_HINT_BUCKETS: &[(&[&str], &[&str])] = &[
    (&["kubernetes", "kubernetes-cluster", "kubernetes.cluster", "aks", "managedcluster", "managedclusters", "k8s", "nodepool", "node pool"], &["managedclusters", "kubernetes", "aks", "kubernetes-node-pool"]),
    (&["object-storage", "azure storage", "azure blob", "blob storage", "storageaccount", "storageaccounts", "storage.account"], &["storageaccounts", "object-storage", "storage"]),
    (&["vm-scale-set", "vmss", "virtualmachinescaleset", "virtualmachinescalesets", "virtual machine scale set"], &["virtualmachinescalesets", "vm-scale-set", "vmss"]),
    (&["compute.vm", "virtual-machine", "virtualmachine", "virtualmachines", "windows", "linux", "ubuntu", "debian", "rhel", "suse", "centos", "almalinux", "rocky", "mariner", "azure linux"], &["virtualmachines", "compute.vm", "virtual-machine"]),
    (&["container-app", "containerapp", "containerapps", "compute.container-app"], &["containerapps", "container-app", "compute.container-app"]),
    (&["compute.container-group", "container-group", "containerinstance", "containergroups", "container instances"], &["containergroups", "container-group", "compute.container-group"]),
    (&["container-registry", "container registry", "azure container registry", "containerregistry", "microsoft.containerregistry/registries", "acr"], &["containerregistry", "registries", "container-registry"]),
    (&["postgresql", "postgres", "dbforpostgresql"], &["postgresql", "dbforpostgresql", "postgresql-server"]),
    (&["sql-managed-instance", "sql managed instance", "managedinstances"], &["managedinstances", "sql-managed-instance"]),
    (&["arc-sql-server", "arc-enabled sql", "arc sql"], &["azurearcdata", "arc-sql-server"]),
    (&["sql-database", "sql-server", "azure sql", "mssql", "microsoft.sql"], &["microsoft.sql", "sql-database", "sql-server"]),
    (&["nosql-database", "cosmos-db", "cosmosdb", "cosmos db", "documentdb"], &["documentdb", "cosmos", "nosql-database"]),
    (&["mysql-server", "mysql", "mariadb", "dbformysql"], &["dbformysql", "mysql", "mariadb"]),
    (&["oracle-db", "oracle database", "oracle.database", "odaa"], &["oracle.database", "oracle"]),
    (&["avs-privatecloud", "vmware", "vsan", "microsoft.avs", "privateclouds"], &["microsoft.avs", "privateclouds"]),
    (&["avd-hostpool", "virtual desktop", "hostpool", "hostpools", "desktopvirtualization", "fslogix"], &["desktopvirtualization", "hostpools", "avd-hostpool"]),
    (&["databricks", "databricks-workspace"], &["databricks", "databricks-workspace"]),
    (&["data-explorer-cluster", "data explorer", "kusto"], &["kusto", "data-explorer-cluster"]),
    (&["data-factory", "datafactory"], &["datafactory", "data-factory"]),
    (&["synapse-workspace", "synapse"], &["synapse", "synapse-workspace"]),
    (&["secret-store", "key-vault", "key vault", "keyvault", "keyvault/vaults"], &["keyvault", "keyvault/vaults", "secret-store"]),
    (&["backup-vault", "recovery services", "recoveryservices", "azure backup", "dataprotection", "backupvaults"], &["backup-vault", "recoveryservices", "dataprotection/backupvaults"]),
    (&["cache-redis", "azure cache", "redis cache", "cache/redis", "redis"], &["cache/redis", "redis", "cache"]),
    (&["network.nsg", "networksecuritygroup", "networksecuritygroups", "nsg"], &["networksecuritygroups", "network.nsg"]),
    (&["network.vnet", "virtualnetwork", "virtualnetworks", "vnet"], &["virtualnetworks", "network.vnet"]),
    (&["network.subnet", "subnet", "subnets"], &["subnets", "network.subnet"]),
    (&["network.public-ip", "publicip", "publicipaddresses"], &["publicipaddresses", "network.public-ip"]),
    (&["network.load-balancer", "loadbalancer", "loadbalancers", "load balancer"], &["loadbalancers", "network.load-balancer"]),
    (&["network.nat-gateway", "natgateway", "natgateways", "nat gateway"], &["natgateways", "network.nat-gateway"]),
    (&["application-gateway", "applicationgateway", "applicationgateways", "network.application-gateway"], &["applicationgateways", "network.application-gateway"]),
    (&["azure-firewall", "azurefirewalls", "network.firewall", "azure firewall"], &["azurefirewalls", "network.firewall"]),
    (&["cdn-frontdoor", "frontdoor", "frontdoors", "front door", "cdn/profiles", "network.cdn-profile", "azure cdn"], &["cdn/profiles", "frontdoors", "network.cdn-profile"]),
    (&["vpn-gateway", "vpngateway", "virtualnetworkgateways", "network.vpn-gateway", "expressroute", "virtualwan", "virtualwans", "virtual wan"], &["virtualnetworkgateways", "expressroute", "virtualwans", "network.vpn-gateway"]),
    (&["private-endpoint", "privateendpoints", "privatelink"], &["privateendpoints", "network.private-endpoint"]),
    (&["managed-identity", "managed identity", "userassignedidentities", "entra id", "microsoft entra", "azure active directory", "rbac", "role-assignment", "roleassignments"], &["userassignedidentities", "managed-identity", "roleassignments", "authorization.role-assignment"]),
    (&["api-gateway", "apim", "apimanagement", "api management"], &["apimanagement", "api-gateway"]),
    (&["vm-extension", "compute.vm-extension"], &["virtualmachines", "compute.vm", "virtual-machine", "extensions"]),
    (&["service-bus", "service-bus-namespace", "servicebus", "service bus"], &["microsoft.servicebus", "servicebus", "service-bus"]),
    (&["event-hub", "eventhub", "event hubs"], &["microsoft.eventhub", "eventhub", "event-hub"]),
    (&["event-grid", "event-grid-namespace", "eventgrid", "event grid"], &["eventgrid", "event-grid-topic", "event-grid-namespace"]),
    (&["bastion", "bastionhosts", "network.bastion-host"], &["bastionhosts", "bastion", "network.bastion-host"]),
    (&["app-service", "app-service-plan", "compute.web-app", "web/sites", "webapp", "functionapp", "compute.function", "node.js", "nodejs"], &["microsoft.web/sites", "app-service", "app-service-plan", "compute.web-app", "compute.function", "containerapps"]),
    (&["managed-disk", "managed disk", "manageddisk", "microsoft.compute/disks"], &["microsoft.compute/disks", "disk"]),
    (&["log-workspace", "operationalinsights", "log analytics", "action-group"], &["operationalinsights", "log-workspace", "action-group"]),
    (&["llm-endpoint", "llm-model-deployment", "cognitiveservices", "openai", "ai-project"], &["cognitiveservices", "llm-endpoint", "llm-model-deployment", "ai-project"]),
    (&["ml-workspace", "machine learning", "machinelearningservices"], &["machinelearningservices", "ml-workspace"]),
    (&["iot-hub", "iothub", "iothubs", "microsoft.devices/iothubs"], &["iothubs", "iot-hub"]),
    (&["automation-account", "automationaccounts"], &["automationaccounts", "automation-account"]),
    (&["data-governance-account", "purview"], &["purview", "data-governance-account"]),
    (&["workflow.logic-app", "logic-app", "logicapp", "logic apps", "logic/workflows"], &["logic/workflows", "workflow.logic-app"]),
];

pub(super) fn is_vm_auxiliary_resource_type(rt_low: &str) -> bool {
    rt_low.contains("vm-run-command")
        || rt_low.contains("vm-extension")
        || rt_low.contains("vm-shutdown-schedule")
        || rt_low.contains("vm-scale-set")
        || rt_low.contains("virtualmachinescaleset")
        || rt_low.contains("virtualmachines/extensions")
        || rt_low.contains("virtualmachines/runcommands")
}

pub(super) fn is_compute_vm_resource_type(rt_low: &str) -> bool {
    if is_vm_auxiliary_resource_type(rt_low) {
        return false;
    }
    rt_low == "compute.vm"
        || rt_low.starts_with("compute.vm/")
        || rt_low == "virtual-machine"
        || rt_low.ends_with("/virtual-machine")
        || rt_low == "virtualmachines"
        || rt_low.ends_with("/virtualmachines")
}

pub(super) fn resource_type_matches_token(rt_low: &str, token: &str) -> bool {
    if rt_low == token {
        return true;
    }
    if matches!(token, "compute.vm" | "virtualmachines" | "virtual-machine") {
        return is_compute_vm_resource_type(rt_low);
    }
    rt_low.contains(token)
}

pub(super) fn compute_resource_canon_mask(rt_low: &str) -> u64 {
    let mut mask = 0u64;
    for (i, (_, rt_keys)) in CANON_TYPE_HINT_BUCKETS.iter().enumerate() {
        if rt_keys
            .iter()
            .any(|rk| resource_type_matches_token(rt_low, rk))
        {
            mask |= 1u64 << i;
        }
    }
    mask
}

pub(super) fn compute_hint_canon_mask(hint_low: &str) -> u64 {
    let trimmed = hint_low.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let mut mask = 0u64;
    // Preserve exact canonical short rule resource types (e.g. "cache", "disk", "storage")
    // without allowing those bare words to misfire inside free-text advisory titles.
    let exact_alias: Option<&str> = match trimmed {
        "cache" => Some("cache-redis"),
        "disk" => Some("managed-disk"),
        "storage" => Some("object-storage"),
        "cdn" => Some("cdn-frontdoor"),
        "entra" => Some("managed-identity"),
        _ => None,
    };
    let effective = exact_alias.unwrap_or(trimmed);
    for (i, (hint_keys, _)) in CANON_TYPE_HINT_BUCKETS.iter().enumerate() {
        if i >= 64 {
            break;
        }
        if hint_keys
            .iter()
            .any(|hk| contains_word_token(effective, hk))
        {
            mask |= 1u64 << i;
        }
    }
    mask
}

#[cfg(test)]
pub(super) fn resource_matches_type_hint(res: &ObservedOntologyResource, raw_hint: &str) -> bool {
    let hint = raw_hint.trim().to_ascii_lowercase();
    if hint.is_empty()
        || hint == "azure.resource"
        || hint == "all"
        || hint == "resource"
        || hint.contains("current-resourcetype")
    {
        return false;
    }
    let rt = res.resource_type_low.as_str();
    if resource_type_matches_token(rt, &hint) {
        return true;
    }
    (compute_hint_canon_mask(&hint) & compute_resource_canon_mask(rt)) != 0
}

pub(super) fn format_unix_secs_iso(secs: u64) -> String {
    if secs == 0 {
        return String::new();
    }
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_observation_evidence_json(
    onto_index: &GovernanceOntologyIndex,
    type_hints: &[String],
    evaluated: bool,
    violated_refs: &[String],
    compliant_refs: &[String],
    abstained_refs: &[String],
    violated_count: i64,
    compliant_count: i64,
    abstained_count: i64,
    observed_by_agent: &str,
    last_checked_secs: u64,
    max_items: usize,
    force_unobservable_reason: Option<&str>,
) -> Value {
    let mut matched: Vec<Value> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    let mut total_matched = 0usize;

    let mut push_ref = |raw_ref: &str, verdict: &str, reason_ko: &str| {
        let trimmed = raw_ref.trim();
        if trimmed.is_empty() || !seen_ids.insert(trimmed.to_string()) {
            return;
        }
        total_matched += 1;
        if matched.len() >= max_items {
            return;
        }
        let found_res = onto_index
            .by_id
            .get(trimmed)
            .and_then(|&idx| onto_index.resources.get(idx))
            .or_else(|| {
                if onto_index.by_id.is_empty() {
                    onto_index.resources.iter().find(|r| r.id == trimmed)
                } else {
                    None
                }
            });
        if let Some(res) = found_res {
            matched.push(json!({
                "resource_id": res.id,
                "name": res.name,
                "resource_type": res.resource_type,
                "resource_group": res.resource_group,
                "subscription_id": res.subscription_id,
                "verdict": verdict,
                "reason_ko": reason_ko,
                "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&res.id))
            }));
        } else {
            let short_name = trimmed.rsplit('/').next().unwrap_or(trimmed);
            matched.push(json!({
                "resource_id": trimmed,
                "name": short_name,
                "resource_type": type_hints.first().cloned().unwrap_or_else(|| "azure.resource".to_string()),
                "resource_group": extract_resource_group_from_id(trimmed, &json!({})),
                "subscription_id": extract_subscription_scope_from_id(trimmed, &json!({})),
                "verdict": verdict,
                "reason_ko": reason_ko,
                "ontology_link": format!("/governance/ontology?item={}", encode_query_component(trimmed))
            }));
        }
    };

    for r in violated_refs {
        push_ref(r, "violated", "에이전트 실측 위반 감지");
    }
    for r in abstained_refs {
        push_ref(r, "abstained", "근거 불충분 · 안전 보류");
    }
    for r in compliant_refs {
        push_ref(r, "compliant", "에이전트 실측 기준 준수");
    }

    if !type_hints.is_empty() {
        let mut norm_hints: Vec<String> = Vec::with_capacity(type_hints.len());
        let mut hint_canon_mask = 0u64;
        for raw_hint in type_hints {
            let hint = raw_hint.trim().to_ascii_lowercase();
            if hint.is_empty()
                || hint == "azure.resource"
                || hint == "all"
                || hint == "resource"
                || hint.contains("current-resourcetype")
            {
                continue;
            }
            hint_canon_mask |= compute_hint_canon_mask(&hint);
            norm_hints.push(hint);
        }
        if !norm_hints.is_empty() {
            let matching = onto_index.of_types(|low, mask| {
                (mask & hint_canon_mask) != 0
                    || norm_hints.iter().any(|h| resource_type_matches_token(low, h))
            });
            for (_, res) in matching {
                // A resource is in the index once, so only the references above can repeat it.
                if !seen_ids.contains(&res.id) {
                    total_matched += 1;
                    if matched.len() < max_items {
                        let (verdict, reason_ko) = if evaluated
                            && violated_count == 0
                            && abstained_count == 0
                            && compliant_count > 0
                        {
                            ("compliant", "인벤토리 실측 확인 · 기준 준수")
                        } else if evaluated {
                            ("observed", "에이전트 관측 범위 내 리소스")
                        } else {
                            ("candidate", "구독 인벤토리 매칭 후보 (상세 속성 확인 대기)")
                        };
                        matched.push(json!({
                            "resource_id": res.id,
                            "name": res.name,
                            "resource_type": res.resource_type,
                            "resource_group": res.resource_group,
                            "subscription_id": res.subscription_id,
                            "verdict": verdict,
                            "reason_ko": reason_ko,
                            "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&res.id))
                        }));
                    }
                }
            }
        }
    }

    let eff_secs = if last_checked_secs > 0 {
        last_checked_secs
    } else {
        onto_index.latest_updated_secs
    };
    let now_secs = now_unix_secs();
    let freshness_seconds = if eff_secs > 0 {
        Some(now_secs.saturating_sub(eff_secs))
    } else {
        None
    };

    let has_canonical_resource_hint = type_hints
        .iter()
        .any(|h| compute_hint_canon_mask(&h.trim().to_ascii_lowercase()) != 0);

    let observability_tier = if evaluated {
        "auto_observed"
    } else if total_matched > 0 {
        "partially_observed"
    } else if onto_index.db_measured && has_canonical_resource_hint && !onto_index.resources.is_empty() {
        "not_in_scope"
    } else if force_unobservable_reason.is_some() {
        "unobservable_manual"
    } else {
        "unobservable_manual"
    };

    let unverified_candidates = matched
        .iter()
        .filter(|m| m.get("verdict").and_then(Value::as_str) == Some("candidate"))
        .count();

    json!({
        "observability_tier": observability_tier,
        "observed_by_agent": if evaluated { observed_by_agent } else { "fdai.pantheon.huginn" },
        "last_checked_at": format_unix_secs_iso(eff_secs),
        "freshness_seconds": freshness_seconds,
        "summary": {
            "matched_total": total_matched.max((violated_count + compliant_count + abstained_count).max(0) as usize),
            "violated_count": violated_count,
            "compliant_count": compliant_count,
            "abstained_count": abstained_count,
            "unverified_candidate_count": unverified_candidates
        },
        "matched_resources": matched,
        "truncated": total_matched > max_items,
        "execution_authority": false
    })
}

pub(super) fn standard_framework_interview_choices() -> Value {
    json!([
        {
            "code": "implemented_verified",
            "title_ko": "적용 완료 및 증적 확인됨",
            "title_en": "Implemented and verified with evidence"
        },
        {
            "code": "partial_with_mitigation",
            "title_ko": "부분 적용 · 보완 통제 운영 중",
            "title_en": "Partially implemented with compensating controls"
        },
        {
            "code": "planned_remediation",
            "title_ko": "미적용 · 개선 작업 예정",
            "title_en": "Not yet implemented: remediation scheduled"
        },
        {
            "code": "not_applicable_scope",
            "title_ko": "해당 없음 (현재 워크로드 범위 외)",
            "title_en": "Not applicable to current workload scope"
        }
    ])
}

pub(super) fn standard_cve_interview_choices() -> Value {
    json!([
        {
            "code": "patched_verified",
            "title_ko": "보안 패치·고정 버전 적용 완료 확인",
            "title_en": "Security patch / fixed version verified"
        },
        {
            "code": "mitigation_applied",
            "title_ko": "완화 조치(WAF/격리/설정 차단) 적용됨",
            "title_en": "Compensating mitigation (WAF/isolation/config) applied"
        },
        {
            "code": "not_affected_component",
            "title_ko": "해당 취약 컴포넌트/버전 미사용 (비영향)",
            "title_en": "Vulnerable component or version not in use"
        },
        {
            "code": "remediation_scheduled",
            "title_ko": "영향 가능 · 패치/교체 일정 수립 필요",
            "title_en": "Potentially affected: remediation scheduled"
        }
    ])
}

pub(super) fn standard_unknown_vuln_interview_choices() -> Value {
    json!([
        {
            "code": "reviewed_false_positive",
            "title_ko": "코드·운영 확인 완료 (오탐/비도달 경로)",
            "title_en": "Reviewed: false positive / unreachable path"
        },
        {
            "code": "mitigation_in_place",
            "title_ko": "외부 경계·권한 격리로 완화 확인",
            "title_en": "Mitigated via boundary or RBAC isolation"
        },
        {
            "code": "needs_dynamic_proof",
            "title_ko": "동적 입증(Kata/스캐너) 및 패치 조치 필요",
            "title_en": "Needs dynamic proof (Kata/scanner) and remediation"
        }
    ])
}

pub(super) fn extract_hints_from_rule_ids_and_text(
    linked_rules: &[String],
    area: &str,
    title: &str,
) -> Vec<String> {
    super::framework_live_evaluator::extract_canonical_resource_hints(linked_rules, area, title, "")
}

pub(super) fn format_rule_resource_type(raw: &str) -> String {
    let trimmed = raw.trim();
    let low = trimmed.to_ascii_lowercase();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || low.contains("current-resourcetype")
        || low.contains("current--resourcetype")
    {
        "azure.resource".to_string()
    } else {
        trimmed.to_string()
    }
}

pub(super) fn utf8_truncate(raw: &str, max_chars: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars).collect();
        out.push_str("...");
        out
    }
}

pub(super) struct RuleGuidanceInput<'a> {
    pub(super) rule_id: &'a str,
    pub(super) title_ko: &'a str,
    pub(super) description_ko: &'a str,
    pub(super) resource_type: &'a str,
    pub(super) category: &'a str,
    pub(super) severity: &'a str,
    pub(super) evaluated_properties: &'a str,
    pub(super) remediation_action: &'a str,
    pub(super) remediation_template_ref: &'a str,
    pub(super) check_logic_ref: &'a str,
    pub(super) params: &'a Value,
    pub(super) outcome: Option<&'a BaselineRuleOutcome>,
}

pub(super) fn build_rule_guidance_ko(
    inp: &RuleGuidanceInput<'_>,
) -> (String, String, String, String) {
    let RuleGuidanceInput {
        rule_id,
        title_ko,
        description_ko,
        resource_type,
        category,
        severity,
        evaluated_properties,
        remediation_action,
        remediation_template_ref,
        check_logic_ref,
        params,
        outcome,
    } = *inp;
    let (mut current_state, recommended_config, benefit, verify) = if let Some((
        before,
        after,
        ben,
        ver,
    )) =
        active_rule_guidance_ko(rule_id)
    {
        (
            before.to_string(),
            after.to_string(),
            ben.to_string(),
            ver.to_string(),
        )
    } else {
        let kube_ruleset = params
            .get("kube_bench_ruleset")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let kube_audit = params
            .get("kube_bench_audit")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let policy_cat = params
            .get("azure_policy_category")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let policy_effect = params
            .get("azure_policy_effect_default")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let rem_act = if remediation_action.is_empty() {
            "표준 정책 교정 절차"
        } else {
            remediation_action
        };
        let tpl_part = if remediation_template_ref.is_empty() {
            String::new()
        } else {
            format!(" ({remediation_template_ref})")
        };
        let check_ref = if check_logic_ref.is_empty() {
            rule_id
        } else {
            check_logic_ref
        };
        let prop_part = if evaluated_properties.is_empty() {
            String::new()
        } else {
            format!(" (점검 속성: {evaluated_properties})")
        };

        let res_ko = humanize_doc_resource_ko(resource_type);
        let sev_ko = match severity.to_ascii_lowercase().as_str() {
            "critical" | "sev1" | "p0" => "긴급",
            "high" | "sev2" | "p1" => "높음",
            "low" | "info" => "낮음",
            _ => "보통",
        };
        let cat_ko = match category.to_ascii_lowercase().as_str() {
            "security" => "보안",
            "compliance" => "규정 준수",
            "reliability" | "resilience" => "복원력",
            "config_drift" | "change_safety" => "변경 안전",
            "cost" | "finops" => "비용",
            _ => "운영",
        };
        let before = if !policy_cat.is_empty() {
            format!(
                    "{res_ko} 리소스가 Azure Policy({policy_cat}{}) 기준 「{title_ko}」을 충족하지 않아 {sev_ko} 심각도 위반 위험에 노출되어 있습니다{prop_part}.",
                    if policy_effect.is_empty() {
                        String::new()
                    } else {
                        format!(", 기본 효과: {policy_effect}")
                    }
                )
        } else if !kube_ruleset.is_empty() {
            format!(
                    "{res_ko} 대상 CIS Kubernetes 벤치마크({kube_ruleset}) 항목 「{title_ko}」 기준 미충족 상태가 탐지됩니다 ({check_ref})."
                )
        } else {
            format!(
                    "{res_ko} 리소스 구성이 「{title_ko}」 기준을 충족하지 못하여 {check_ref} 평가에서 {sev_ko} 심각도 위반이 발생합니다{prop_part}."
                )
        };

        let after = format!(
                "{rem_act}{tpl_part} 조치를 통해 {res_ko} 리소스 구성을 「{title_ko}」 기준에 맞게 전환합니다."
            );

        let ben = if !description_ko.is_empty() {
            utf8_truncate(description_ko, 240)
        } else {
            format!(
                    "{res_ko} 리소스의 {cat_ko} 기준 이탈을 규칙 기반으로 탐지하고 {rem_act} 조치를 통해 운영·보안 위험을 사전에 차단합니다."
                )
        };

        let ver = if !kube_audit.is_empty() {
            format!(
                    "점검 명령어({})를 실행하고 다음 인벤토리 수집 주기에서 {check_ref} 검사를 재평가하여 기준 충족 여부를 확인합니다.",
                    utf8_truncate(kube_audit, 140)
                )
        } else if !evaluated_properties.is_empty() {
            format!(
                    "최신 인벤토리 스냅샷의 {evaluated_properties} 속성과 {check_ref} 자동 규칙 평가 결과가 기준 충족 상태로 전환되었는지 확인합니다."
                )
        } else {
            format!(
                    "다음 인벤토리 스냅샷에서 {check_ref} 규칙 재평가 결과가 기준 충족이며 활성 위반 0건인지 확인합니다."
                )
        };

        (before, after, ben, ver)
    };

    if let Some(out) = outcome {
        let total = out.violated + out.compliant + out.abstained;
        if total > 0 {
            let sample_suffix = if out.sample_violated.is_empty() {
                String::new()
            } else {
                format!(" · 대표 위반 대상: {}", out.sample_violated.join(", "))
            };
            current_state.push_str(&format!(
                " [실제 운영 평가 현황: 위반 {}건 · 준수 {}건 · 보류 {}건{}]",
                out.violated, out.compliant, out.abstained, sample_suffix
            ));
        }
    }

    (current_state, recommended_config, benefit, verify)
}

/// Current outcome of every rule, one per rule and resource.
///
/// Only the evaluation says that a resource complies. A resolved finding does not: it may have been
/// closed because the resource or the rule is gone, and the same resource can have an open finding
/// again. An open finding wins over an older evaluation result.
const BASELINE_OUTCOMES_SQL: &str = "\
    WITH results AS ( \
      SELECT regexp_replace(COALESCE(value->>'rule_ref', ''), '^rule:', '') AS rule_id, \
             regexp_replace(COALESCE(value->>'resource_ref', ''), '^resource:', '') AS resource_ref, \
             value->>'outcome' AS outcome, updated_at AS at \
      FROM state_kv WHERE key LIKE 'baseline-evaluation:outcomes:%' \
      UNION ALL \
      SELECT regexp_replace(rule_id, '^rule:', ''), regexp_replace(resource_ref, '^resource:', ''), \
             'violated', detected_at \
      FROM ontology_finding WHERE lower(state) = 'open' \
    ), pairs AS ( \
      SELECT rule_id, resource_ref, \
             CASE WHEN bool_or(outcome = 'violated') THEN 'violated' \
                  WHEN bool_or(outcome = 'compliant') THEN 'compliant' \
                  ELSE 'abstained' END AS outcome, \
             max(at) AS at \
      FROM results WHERE rule_id <> '' AND resource_ref <> '' \
        AND outcome IN ('violated', 'compliant', 'abstained') \
      GROUP BY 1, 2 \
    ) \
    SELECT rule_id, \
           count(*) FILTER (WHERE outcome = 'violated'), \
           count(*) FILTER (WHERE outcome = 'compliant'), \
           count(*) FILTER (WHERE outcome = 'abstained'), \
           array_to_string((array_agg(resource_ref ORDER BY resource_ref) FILTER (WHERE outcome = 'violated'))[1:12], ','), \
           array_to_string((array_agg(resource_ref ORDER BY resource_ref) FILTER (WHERE outcome = 'compliant'))[1:12], ','), \
           array_to_string((array_agg(resource_ref ORDER BY resource_ref) FILTER (WHERE outcome = 'abstained'))[1:8], ','), \
           COALESCE(max(EXTRACT(EPOCH FROM at)::bigint), 0) \
    FROM pairs GROUP BY rule_id";

const BASELINE_OUTCOMES_CACHE_TTL_SECS: u64 = 20;
static BASELINE_OUTCOMES_CACHE: OnceLock<
    RwLock<Option<(u64, Instant, Arc<HashMap<String, BaselineRuleOutcome>>)>>,
> = OnceLock::new();

pub(super) async fn load_baseline_outcomes(
    db: &DbHandle,
) -> Arc<HashMap<String, BaselineRuleOutcome>> {
    if !db.is_configured() {
        return Arc::new(HashMap::new());
    }
    let scope_key = db.cache_scope_key();
    let cache = BASELINE_OUTCOMES_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((cached_scope, ts, map)) = guard.as_ref() {
            if *cached_scope == scope_key && ts.elapsed().as_secs() < BASELINE_OUTCOMES_CACHE_TTL_SECS
            {
                return Arc::clone(map);
            }
        }
    }
    let mut map: HashMap<String, BaselineRuleOutcome> = HashMap::new();
    if let Ok(res) = db.query_single_readonly(BASELINE_OUTCOMES_SQL).await {
        let samples = |raw: String| -> Vec<String> {
            raw.split(',').filter(|s| !s.is_empty()).map(String::from).collect()
        };
        for row in &res.rows {
            map.insert(
                cell_str(row, 0),
                BaselineRuleOutcome {
                    violated: cell_i64(row, 1).unwrap_or(0),
                    compliant: cell_i64(row, 2).unwrap_or(0),
                    abstained: cell_i64(row, 3).unwrap_or(0),
                    sample_violated: samples(cell_str(row, 4)),
                    sample_compliant: samples(cell_str(row, 5)),
                    sample_abstained: samples(cell_str(row, 6)),
                    last_updated_secs: cell_i64(row, 7).unwrap_or(0).max(0) as u64,
                },
            );
        }
    }
    let shared = Arc::new(map);
    if let Ok(mut w) = cache.write() {
        *w = Some((scope_key, Instant::now(), Arc::clone(&shared)));
    }
    shared
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct SubscriptionShieldOperationalRule {
    pub id: String,
    pub signature_id: String,
    pub family: String,
    pub category: String,
    pub severity: String,
    pub origin: String,
    pub source: String,
    pub resource_type: String,
    pub check_logic_kind: String,
    pub check_logic_ref: String,
    pub remediates: String,
    pub locked_mandatory: bool,
    pub exemption_allowed: bool,
    pub disable_allowed: bool,
    #[serde(default)]
    pub mitre_techniques: Vec<String>,
    #[serde(default)]
    pub hacking_cases: Vec<String>,
    pub title_ko: String,
    pub title_en: String,
    pub description_ko: String,
    pub description_en: String,
    pub current_state_ko: String,
    pub recommended_config_ko: String,
    pub benefit_ko: String,
    pub verify_ko: String,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub(super) struct SubscriptionShieldRulePack {
    #[serde(default)]
    pub(super) rules: Vec<SubscriptionShieldOperationalRule>,
}

pub(super) const EMBEDDED_SUB_SHIELD_RULES_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/rules.json");

#[cfg(test)]
mod baseline_outcome_pg_tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_resolved_finding_is_not_a_passed_check() {
        let graph = TestGraph::create("baseline_outcomes", &[], &[]).await;
        graph
            .run(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv SELECT 'baseline-evaluation:outcomes:' || i, \
                   jsonb_build_object('rule_ref', rule, 'resource_ref', res, 'outcome', outcome) \
                   FROM (VALUES (1, 'rule:r', 'resource:a', 'compliant'), (2, 'r', 'b', 'violated'), \
                                (3, 'r', 'reopened', 'compliant'), (4, 'r', 'c', 'abstained')) \
                     AS v(i, rule, res, outcome); \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at) VALUES \
                   ('r', 'b', 'high', 'open', now()), ('r', 'b', 'high', 'resolved', now()), \
                   ('r', 'deleted', 'high', 'resolved', now()), \
                   ('r', 'reopened', 'high', 'open', now()), \
                   ('only-resolved', 'a', 'high', 'resolved', now())",
            )
            .await;
        let outcomes = load_baseline_outcomes(&graph.db).await;
        graph.remove().await;
        let rule = &outcomes["r"];
        assert_eq!((rule.violated, rule.compliant, rule.abstained), (2, 1, 1));
        assert!(!outcomes.contains_key("only-resolved"));
    }
}
