//! Submodule `rules_evaluation` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::shield_live_evaluator::{
    load_inventory_shield_outcomes, not_evaluated_reason_ko, overlay_shield_outcomes, ShieldOutcomes,
};
use super::*;

pub(super) static SUB_SHIELD_RULES_CACHE: OnceLock<Vec<SubscriptionShieldOperationalRule>> =
    OnceLock::new();

pub fn load_subscription_security_operational_rules() -> &'static [SubscriptionShieldOperationalRule]
{
    SUB_SHIELD_RULES_CACHE
        .get_or_init(|| {
            serde_json::from_str::<SubscriptionShieldRulePack>(EMBEDDED_SUB_SHIELD_RULES_JSON)
                .map(|p| p.rules)
                .unwrap_or_default()
        })
        .as_slice()
}

pub fn find_subscription_shield_rule(
    rule_id: &str,
) -> Option<&'static SubscriptionShieldOperationalRule> {
    let key = rule_id.trim();
    if key.is_empty() {
        return None;
    }
    load_subscription_security_operational_rules()
        .iter()
        .find(|r| r.id.eq_ignore_ascii_case(key) || r.signature_id.eq_ignore_ascii_case(key))
}

pub fn is_subscription_shield_locked_rule(rule_id: &str) -> bool {
    find_subscription_shield_rule(rule_id).is_some_and(|r| r.locked_mandatory)
}

pub(super) fn matches_sub_shield_filters(
    r: &SubscriptionShieldOperationalRule,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
) -> bool {
    if let Some(q) = clean_opt(search) {
        let ql = q.to_ascii_lowercase();
        let hay = format!(
            "{} {} {} {} {} {} {} {} {} {}",
            r.id,
            r.signature_id,
            r.family,
            r.title_ko,
            r.title_en,
            r.description_ko,
            r.resource_type,
            r.category,
            r.source,
            r.hacking_cases.join(" "),
        )
        .to_ascii_lowercase();
        if !hay.contains(&ql) {
            return false;
        }
    }
    if let Some(sev) = clean_opt(severity_filter) {
        let low = sev.to_ascii_lowercase();
        let mapped = match low.as_str() {
            "긴급" => "critical",
            "높음" => "high",
            "보통" => "medium",
            "낮음" => "low",
            other => other,
        };
        if !r.severity.eq_ignore_ascii_case(mapped) {
            return false;
        }
    }
    if let Some(cat) = clean_opt(category_filter) {
        if !r
            .category
            .to_ascii_lowercase()
            .contains(&cat.to_ascii_lowercase())
        {
            return false;
        }
    }
    if let Some(orig) = clean_opt(origin_filter) {
        if !r.origin.eq_ignore_ascii_case(orig) {
            return false;
        }
    }
    if let Some(fw) = clean_opt(framework_filter) {
        let fwl = fw.to_ascii_lowercase();
        let src_hay = format!(
            "{} subscription-shield subscription-security.ironclad {}",
            r.source, r.family
        )
        .to_ascii_lowercase();
        if !src_hay.contains(&fwl) {
            return false;
        }
    }
    if let Some(st) = clean_opt(activation_state) {
        for part in st.split('|') {
            let token = part.trim().to_ascii_lowercase();
            match token.as_str() {
                "disabled" | "optional" | "mode:disabled" | "mode:shadow" | "mode:advise" => {
                    return false;
                }
                "locked_constitutional_floor" | "locked" => {
                    if !r.locked_mandatory {
                        return false;
                    }
                }
                "mandatory" | "enabled" | "mode:enforce" | "all" | "" => {}
                _ => {}
            }
        }
    }
    true
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SubscriptionShieldLiveRuleOutcome {
    pub evaluated: bool,
    pub violated: u64,
    pub compliant: u64,
    pub abstained: u64,
    pub total_evaluated: u64,
    pub sample_violated_resources: Vec<String>,
    pub observed_at_ms: i64,
}

/// Reads the outcomes the operator service reported. A signature it did not report stays absent:
/// having looked at the subscription does not mean every rule was judged.
#[must_use]
pub fn parse_operator_shield_outcomes(
    payload: &Value,
) -> std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome> {
    let mut out = std::collections::HashMap::new();
    let Some(map) = payload
        .get("outcomes_by_signature")
        .and_then(Value::as_object)
    else {
        return out;
    };
    let global_evaluated = payload
        .get("evaluated")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let global_obs = payload
        .get("observed_at_ms")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);

    for (sig_id, val) in map {
        let evaluated = val
            .get("evaluated")
            .and_then(Value::as_bool)
            .unwrap_or(global_evaluated);
        let violated = val.get("violated").and_then(Value::as_u64).unwrap_or(0);
        let compliant = val.get("compliant").and_then(Value::as_u64).unwrap_or(0);
        let abstained = val.get("abstained").and_then(Value::as_u64).unwrap_or(0);
        let total_evaluated = val
            .get("total_evaluated")
            .and_then(Value::as_u64)
            .unwrap_or(violated.saturating_add(compliant));
        let sample_violated_resources = val
            .get("sample_violated_resources")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .take(5)
                    .map(|s| utf8_truncate(s, 256))
                    .collect()
            })
            .unwrap_or_default();
        let observed_at_ms = val
            .get("observed_at_ms")
            .and_then(Value::as_i64)
            .unwrap_or(global_obs)
            .max(0);
        out.insert(
            sig_id.clone(),
            SubscriptionShieldLiveRuleOutcome {
                evaluated,
                violated,
                compliant,
                abstained,
                total_evaluated,
                sample_violated_resources,
                observed_at_ms,
            },
        );
    }
    out
}

const SHIELD_LIVE_OUTCOMES_CACHE_TTL_SECS: u64 = 20;
static SHIELD_LIVE_OUTCOMES_CACHE: OnceLock<
    RwLock<
        Option<(
            u64,
            Instant,
            std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome>,
        )>,
    >,
> = OnceLock::new();

pub async fn load_subscription_shield_live_outcomes(
    db: &DbHandle,
) -> std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome> {
    if !db.is_configured() {
        return std::collections::HashMap::new();
    }
    let scope_key = db.cache_scope_key();
    let cache = SHIELD_LIVE_OUTCOMES_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((cached_scope, ts, map)) = guard.as_ref() {
            if *cached_scope == scope_key
                && ts.elapsed().as_secs() < SHIELD_LIVE_OUTCOMES_CACHE_TTL_SECS
            {
                return map.clone();
            }
        }
    }
    let (reported, mut outcomes) = tokio::join!(
        db.query_single_readonly(
            "SELECT value::text FROM state_kv WHERE key = 'operator-state:security:subscription-shield:rule-outcomes' LIMIT 1",
        ),
        load_inventory_shield_outcomes(db),
    );
    let reported = reported
        .ok()
        .and_then(|qr| qr.rows.first().map(|row| cell_str(row, 0)))
        .filter(|s| !s.is_empty())
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .map(|val| parse_operator_shield_outcomes(&val))
        .unwrap_or_default();
    overlay_shield_outcomes(&mut outcomes, &reported);
    if outcomes.is_empty() {
        return outcomes;
    }
    if let Ok(mut w) = cache.write() {
        *w = Some((scope_key, Instant::now(), outcomes.clone()));
    }
    outcomes
}

/// The outcomes of the live inventory with the ones the operator service reported on top.
pub(super) async fn resolve_shield_outcomes(
    db: &DbHandle,
    reported: Option<&ShieldOutcomes>,
) -> ShieldOutcomes {
    let mut outcomes = load_subscription_shield_live_outcomes(db).await;
    if let Some(reported) = reported {
        overlay_shield_outcomes(&mut outcomes, reported);
    }
    outcomes
}

/// Why a catalog rule has no outcome. FDAI cannot evaluate some rules, and does not collect the
/// value of others, so waiting for the next cycle will not change those.
pub(super) fn catalog_rule_not_evaluated_reason_ko(rule: &CachedRuleDetail) -> &'static str {
    if !rule.has_evaluator() && !rule.check_logic_kind.trim().eq_ignore_ascii_case("expression") {
        "FDAI에 이 규칙을 판정하는 평가기가 아직 없어 참고용으로만 보여 줍니다."
    } else if !rule.has_evaluator() {
        "FDAI에 이 조건을 직접 판정하는 평가기가 없습니다. Azure Policy에 할당해야 준수 여부를 확인할 수 있습니다."
    } else if rule.input_not_collected() {
        "이 규칙이 판정에 쓰는 값을 아직 수집하지 않아 결과를 낼 수 없습니다."
    } else {
        "최근 평가에서 이 규칙의 결과가 나오지 않았습니다. 대상 리소스가 없거나 평가가 실행되지 않았습니다."
    }
}

pub(super) fn render_subscription_shield_rule_json(
    r: &SubscriptionShieldOperationalRule,
    summary_only: bool,
    live_outcome: Option<&SubscriptionShieldLiveRuleOutcome>,
) -> Value {
    let activation_policy = if r.locked_mandatory {
        "locked_constitutional_floor"
    } else {
        "mandatory_critical_high"
    };
    let activation_reason = if r.locked_mandatory {
        "헌법적 보안 안전 바닥(절대 잠금 · 비활성화 및 예외 불가)"
    } else {
        "구독 보안 가드 필수 보안 규칙(Critical/High · Var HIL 기한부 예외만 허용)"
    };
    let condition_display = format!(
        "kind: {}\nreference: {}\nresource_type: {}\nseverity: {}\nlocked_mandatory: {}\nexemption_allowed: {}\nmitre: {}",
        r.check_logic_kind,
        r.check_logic_ref,
        r.resource_type,
        r.severity,
        r.locked_mandatory,
        r.exemption_allowed,
        r.mitre_techniques.join(", ")
    );
    let (baseline_outcomes, findings_24h) = match live_outcome {
        Some(o) if o.evaluated => (
            json!({
                "evaluated": true,
                "violated": o.violated,
                "compliant": o.compliant,
                "abstained": o.abstained,
                "total_evaluated": o.total_evaluated,
                "sample_violated_resources": o.sample_violated_resources,
                "observed_at_ms": o.observed_at_ms.max(0)
            }),
            finding_facts::decided_violations(
                i64::try_from(o.violated).unwrap_or(i64::MAX),
                i64::try_from(o.compliant).unwrap_or(i64::MAX),
            )
            .map_or(Value::Null, |n| json!(n)),
        ),
        _ => (
            json!({
                "evaluated": false,
                "violated": 0,
                "compliant": 0,
                "abstained": 0,
                "total_evaluated": 0,
                "sample_violated_resources": [],
                "not_evaluated_reason_ko": not_evaluated_reason_ko(&r.signature_id)
            }),
            Value::Null,
        ),
    };
    if summary_only {
        json!({
            "id": r.id,
            "rule_id": r.id,
            "signature_id": r.signature_id,
            "family": r.family,
            "title": r.title_ko,
            "title_ko": r.title_ko,
            "title_en": r.title_en,
            "summary": utf8_truncate(&r.description_ko, 180),
            "category": r.category,
            "severity": r.severity,
            "origin": "active",
            "source": r.source,
            "resource_type": r.resource_type,
            "remediation_action": r.remediates,
            "baseline_outcomes": baseline_outcomes,
            "findings_24h": findings_24h,
            "mode": "Enforce",
            "enabled": true,
            // No agent proposes a change for these rules, so a person fixes what they find.
            "detect_only": true,
            "mandatory_active": true,
            "locked_mandatory": r.locked_mandatory,
            "exemption_allowed": r.exemption_allowed,
            "can_deactivate": false,
            "activation_policy": activation_policy,
            "detail_loaded": false
        })
    } else {
        let guidance_en = rule_guidance_en(&r.id).cloned().unwrap_or_default();
        json!({
            "id": r.id,
            "rule_id": r.id,
            "signature_id": r.signature_id,
            "family": r.family,
            "title": r.title_ko,
            "title_ko": r.title_ko,
            "title_en": r.title_en,
            "description_ko": r.description_ko,
            "description_en": r.description_en,
            "summary": r.description_ko,
            "category": r.category,
            "severity": r.severity,
            "origin": "active",
            "raw_origin": r.origin,
            "source": r.source,
            "resource_type": r.resource_type,
            "remediates": r.remediates,
            "remediation_action": r.remediates,
            "remediation_template_ref": "",
            "evaluated_properties": format!("subscription-shield::{}", r.signature_id),
            "trigger_signals": r.hacking_cases.join(", "),
            "mitre_techniques": r.mitre_techniques,
            "hacking_cases": r.hacking_cases,
            "check_logic_kind": r.check_logic_kind,
            "check_logic_ref": r.check_logic_ref,
            "check_logic_body": condition_display,
            "condition": condition_display,
            "parameters": json!({
                "rule_set_id": "subscription-security.ironclad",
                "locked_mandatory": r.locked_mandatory,
                "exemption_allowed": r.exemption_allowed,
                "autonomy_mode": "shadow",
                "requires_hil_approval": true
            }),
            "source_url": "rule-catalog/subscription-security/rules.json",
            "current_state_ko": r.current_state_ko,
            "recommended_config_ko": r.recommended_config_ko,
            "benefit_ko": r.benefit_ko,
            "verify_ko": r.verify_ko,
            "current_state_en": guidance_en.current_state,
            "recommended_config_en": guidance_en.recommended_config,
            "benefit_en": guidance_en.benefit,
            "verify_en": guidance_en.verify,
            "baseline_outcomes": baseline_outcomes,
            "findings_24h": findings_24h,
            "mode": "Enforce",
            "enabled": true,
            // No agent proposes a change for these rules, so a person fixes what they find.
            "detect_only": true,
            "mandatory_active": true,
            "locked_mandatory": r.locked_mandatory,
            "exemption_allowed": r.exemption_allowed,
            "can_deactivate": false,
            "activation_updated_by": "subscription-security-policy",
            "activation_reason": activation_reason,
            "activation_policy": activation_policy,
            "detail_loaded": true
        })
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_rules_filtered(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Value {
    fetch_rules_filtered_view(
        db,
        activation_state,
        search,
        severity_filter,
        category_filter,
        origin_filter,
        framework_filter,
        limit,
        offset,
        false,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_rules_filtered_view(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
    summary_only: bool,
) -> Value {
    fetch_rules_filtered_view_with_outcomes(
        db,
        activation_state,
        search,
        severity_filter,
        category_filter,
        origin_filter,
        framework_filter,
        limit,
        offset,
        summary_only,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn fetch_rules_filtered_view_with_outcomes(
    db: &DbHandle,
    activation_state: Option<&str>,
    search: Option<&str>,
    severity_filter: Option<&str>,
    category_filter: Option<&str>,
    origin_filter: Option<&str>,
    framework_filter: Option<&str>,
    limit: Option<usize>,
    offset: Option<usize>,
    summary_only: bool,
    injected_shield_outcomes: Option<
        &std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome>,
    >,
) -> Value {
    let lim = clamp_limit(limit, if summary_only { 30 } else { 100 }, 200);
    let off = offset.unwrap_or(0).min(100_000);

    let (snap_res, overrides_res, outcomes_map, onto_index) = tokio::join!(
        load_rule_catalog_snapshot(db),
        load_rule_overrides(db),
        load_baseline_outcomes(db),
        load_governance_ontology_index(db),
    );

    let sub_shield_all = load_subscription_security_operational_rules();
    let sub_shield_total = sub_shield_all.len() as u64;
    let sub_shield_critical = sub_shield_all
        .iter()
        .filter(|r| r.severity.eq_ignore_ascii_case("critical"))
        .count() as u64;
    let sub_shield_high = sub_shield_all
        .iter()
        .filter(|r| r.severity.eq_ignore_ascii_case("high"))
        .count() as u64;
    let sub_shield_locked = sub_shield_all.iter().filter(|r| r.locked_mandatory).count() as u64;
    let mut sub_shield_matched: Vec<&SubscriptionShieldOperationalRule> = sub_shield_all
        .iter()
        .filter(|r| {
            matches_sub_shield_filters(
                r,
                activation_state,
                search,
                severity_filter,
                category_filter,
                origin_filter,
                framework_filter,
            )
        })
        .collect();

    let shield_outcomes = resolve_shield_outcomes(db, injected_shield_outcomes).await;
    let detected_only = finding_facts::wants_detected(activation_state);
    if detected_only {
        sub_shield_matched
            .retain(|r| finding_facts::shield_rule_detected(shield_outcomes.get(&r.signature_id)));
    }
    let sub_shield_matched_cnt = sub_shield_matched.len() as u64;

    let Ok(snap) = snap_res else {
        // If PostgreSQL is offline, still allow inspecting subscription-security catalog rules
        // when explicitly queried by framework/source, locked state, or `sub-shield.` search.
        let explicit_shield_query = clean_opt(framework_filter)
            .is_some_and(|fw| fw.to_ascii_lowercase().contains("subscription-shield"))
            || clean_opt(activation_state)
                .is_some_and(|st| st.eq_ignore_ascii_case("locked_constitutional_floor"))
            || clean_opt(search).is_some_and(|q| q.to_ascii_lowercase().contains("sub-shield"));
        if explicit_shield_query {
            let paged_rules: Vec<Value> = sub_shield_matched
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
            let has_more = off.saturating_add(paged_rules.len()) < sub_shield_matched.len();
            let mut payload = json!({
                "measurement_status": "measured",
                "source": "subscription-security-catalog",
                "view": if summary_only { "summary" } else { "full" },
                "mandatory_severities": ["critical", "high"],
                "total": sub_shield_total,
                "filtered_total": sub_shield_matched_cnt,
                "limit": lim,
                "offset": off,
                "has_more": has_more,
                "facets": {
                    "by_origin": { "active": sub_shield_total, "collected": 0, "raw_active": sub_shield_total, "raw_collected": 0 },
                    "by_severity": { "critical": sub_shield_critical, "high": sub_shield_high, "medium": 0, "low": 0 }
                },
                "summary": {
                    "total": sub_shield_total,
                    "mandatory_count": sub_shield_total,
                    "locked_mandatory_count": sub_shield_locked,
                    "enabled_count": sub_shield_total,
                    "disabled_count": 0
                },
                "rules": paged_rules
            });
            if !summary_only {
                if let Some(obj) = payload.as_object_mut() {
                    let items_clone = obj.get("rules").cloned().unwrap_or_else(|| json!([]));
                    obj.insert("items".to_string(), items_clone);
                }
            }
            return payload;
        }
        return db.not_measured(
            "governance",
            "/api/v1/governance/rules",
            "postgres_unreachable",
        );
    };

    let overrides_map = match overrides_res {
        Ok(overrides) => overrides,
        Err(reason) => return db.not_measured("governance", "/api/v1/governance/rules", reason),
    };
    let override_of = |entry: &CachedRuleDetail| {
        overrides_map
            .get(&entry.rule_id)
            .and_then(|o| o.get("enabled"))
            .and_then(Value::as_bool)
    };
    let total_all = snap.details_total + sub_shield_total;
    let mandatory_total = snap.details_mandatory + sub_shield_total;
    let non_mandatory_active = if overrides_map.is_empty() {
        snap.details_non_mandatory_active
    } else {
        snap.details
            .iter()
            .filter(|entry| {
                let activation = entry.activation(override_of(entry));
                activation.enabled && !activation.mandatory
            })
            .count() as u64
    };
    let origin_active_raw = snap.details_origin_active + sub_shield_total;
    let origin_collected_raw = snap.details_origin_collected;
    let critical_count = snap.details_critical + sub_shield_critical;
    let high_count = snap.details_high + sub_shield_high;
    let medium_count = snap.details_medium;
    let low_count = snap.details_low;

    let enabled_total = (mandatory_total + non_mandatory_active).min(total_all);
    let disabled_total = total_all.saturating_sub(enabled_total);

    let search_low = clean_opt_bounded(search).map(|q| q.to_lowercase());
    let sev_mapped = clean_opt_bounded(severity_filter).map(|sev| {
        let low = sev.to_ascii_lowercase();
        match low.as_str() {
            "긴급" => String::from("critical"),
            "높음" => String::from("high"),
            "보통" => String::from("medium"),
            "낮음" => String::from("low"),
            _ => low,
        }
    });
    let cat_low = clean_opt_bounded(category_filter).map(|c| {
        let low = c.to_lowercase();
        match low.as_str() {
            "보안" => String::from("security"),
            "규정 준수" | "규정준수" => String::from("compliance"),
            "sre" | "복원력" | "신뢰성" => String::from("reliability"),
            "변경안전" | "변경 안전" => String::from("config_drift"),
            "비용" => String::from("cost"),
            _ => low,
        }
    });
    let orig_exact = clean_opt_bounded(origin_filter);
    let fw_low = clean_opt_bounded(framework_filter).map(|f| {
        f.to_lowercase()
            .trim()
            .replace([' ', '-'], "_")
    });
    let act_state_low = clean_opt_bounded(activation_state).map(|s| s.to_ascii_lowercase());

    let mut matched_details: Vec<&CachedRuleDetail> = snap
        .details
        .iter()
        .filter(|entry| {
            if let Some(ref q) = search_low {
                if !entry.search_blob_lower.contains(q.as_str()) {
                    return false;
                }
            }
            if let Some(ref sev) = sev_mapped {
                if entry.severity_lower != *sev {
                    return false;
                }
            }
            if let Some(ref cat) = cat_low {
                if !entry.category_lower.contains(cat.as_str()) {
                    return false;
                }
            }
            if let Some(ref orig) = orig_exact {
                if entry.origin != *orig {
                    return false;
                }
            }
            if let Some(ref fw) = fw_low {
                let norm_src = entry.source_lower.replace([' ', '-'], "_");
                if !norm_src.contains(fw.as_str()) {
                    return false;
                }
            }
            if let Some(ref st) = act_state_low {
                let RuleActivation { mandatory, enabled: effective_enabled, mode } =
                    entry.activation(override_of(entry));
                for part in st.split('|') {
                    match part.trim() {
                        "mandatory" if !mandatory => return false,
                        "optional" if mandatory => return false,
                        "enabled" if !effective_enabled => return false,
                        "disabled" if effective_enabled => return false,
                        "detected"
                            if !finding_facts::catalog_rule_detected(
                                entry,
                                effective_enabled,
                                &outcomes_map,
                            ) =>
                        {
                            return false
                        }
                        "mode:enforce" if mode != "Enforce" => return false,
                        "mode:shadow" if mode != "Shadow" => return false,
                        "mode:advise" if mode != "Advise" => return false,
                        "mode:disabled" if mode != "Disabled" => return false,
                        _ => {}
                    }
                }
            }
            true
        })
        .collect();
    matched_details.sort_by_key(|entry| {
        let activation = entry.activation(override_of(entry));
        let tier: u8 = if activation.mandatory {
            0
        } else if activation.enabled {
            1
        } else {
            2
        };
        let sev_rank: u8 = match entry.severity_lower.as_str() {
            "critical" => 0,
            "high" => 1,
            "medium" => 2,
            "low" => 3,
            _ => 4,
        };
        (tier, sev_rank)
    });
    let db_filtered_total = matched_details.len() as u64;
    let cand_list: Vec<Value> =
        if !detected_only
            && clean_opt(origin_filter).is_none_or(|o| o.eq_ignore_ascii_case("candidate"))
        {
            let cand_doc = list_candidate_rules(db).await;
            cand_doc
                .get("candidates")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        } else {
            Vec::new()
        };
    let candidate_matched_cnt = cand_list.len() as u64;
    let filtered_total = db_filtered_total
        .saturating_add(sub_shield_matched_cnt)
        .saturating_add(candidate_matched_cnt);

    let res_cap = if summary_only { 6 } else { 25 };
    // Detected rules of both catalogs share one order, so they are cut into pages after sorting.
    // Only rules that FDAI evaluates can be among them, which keeps this list short.
    let (page_limit, page_offset) = (lim, off);
    let (lim, off) = if detected_only { (filtered_total as usize, 0) } else { (lim, off) };
    let mut rules = Vec::with_capacity(lim);
    if off < sub_shield_matched.len() {
        for r in sub_shield_matched.iter().skip(off).take(lim) {
            let so = shield_outcomes.get(&r.signature_id);
            let mut item = render_subscription_shield_rule_json(r, summary_only, so);
            let hints = vec![r.resource_type.clone()];
            let (ev_flag, v_refs, v_cnt, c_cnt, a_cnt, ts_secs) = match so {
                Some(o) if o.evaluated => (
                    true,
                    o.sample_violated_resources.as_slice(),
                    i64::try_from(o.violated).unwrap_or(0),
                    i64::try_from(o.compliant).unwrap_or(0),
                    i64::try_from(o.abstained).unwrap_or(0),
                    (o.observed_at_ms.max(0) as u64) / 1000,
                ),
                _ => (false, &[][..], 0, 0, 0, 0),
            };
            let obs_ev = build_observation_evidence_json(
                &onto_index,
                &hints,
                ev_flag,
                v_refs,
                &[],
                &[],
                v_cnt,
                c_cnt,
                a_cnt,
                "fdai.pantheon.forseti",
                ts_secs,
                res_cap,
                None,
            );
            if let Some(obj) = item.as_object_mut() {
                obj.insert("observation_evidence".to_string(), obs_ev);
            }
            rules.push(item);
        }
    }
    if rules.len() < lim {
        let cand_skip = off.saturating_sub(sub_shield_matched.len());
        for c in cand_list.iter().skip(cand_skip) {
            if rules.len() >= lim {
                break;
            }
            rules.push(c.clone());
        }
    }
    let prefix_total = sub_shield_matched.len().saturating_add(cand_list.len());
    let db_offset = off.saturating_sub(prefix_total);
    let remaining_slots = lim.saturating_sub(rules.len());
    for entry in matched_details
        .into_iter()
        .skip(db_offset)
        .take(remaining_slots)
    {
        let rule_id = entry.rule_id.clone();
        if rule_id.is_empty() {
            continue;
        }
        let raw_title_ko = entry.title_ko.as_str();
        let title_en = entry.title_en.as_str();
        let description_ko = entry.description_ko.as_str();
        let description_en = entry.description_en.as_str();
        let category = entry.category.as_str();
        let severity = entry.severity.as_str();
        let origin = entry.origin.as_str();
        let source = entry.source.as_str();
        let resource_type = format_rule_resource_type(&entry.resource_type_raw);
        let remediation_action = entry.remediation_action.as_str();
        let remediation_template_ref = entry.remediation_template_ref.as_str();
        let check_logic_kind = entry.check_logic_kind.as_str();
        let check_ref = entry.check_ref.as_str();
        let check_logic_body = entry.check_logic_body.as_str();
        let source_url = entry.source_url.as_str();
        let evaluated_properties = entry.evaluated_properties.as_str();
        let trigger_signals = entry.trigger_signals.as_str();
        let params_val = entry.params_val.clone();

        let title_ko = if !raw_title_ko.trim().is_empty() {
            raw_title_ko.trim().to_string()
        } else {
            humanize_rule_title_ko(title_en, &rule_id, &resource_type)
        };

        let ov = overrides_map.get(&rule_id);
        let RuleActivation { mandatory: mandatory_active, enabled, mode } =
            entry.activation(override_of(entry));
        let evaluator_available = entry.has_evaluator();
        let can_deactivate = evaluator_available && !mandatory_active;

        let outcome = outcomes_map.get(&rule_id);
        let (current_state_ko, recommended_config_ko, benefit_ko, verify_ko) =
            build_rule_guidance_ko(&RuleGuidanceInput {
                rule_id: &rule_id,
                title_ko: &title_ko,
                description_ko,
                resource_type: &resource_type,
                category,
                severity,
                evaluated_properties,
                remediation_action,
                remediation_template_ref,
                check_logic_ref: check_ref,
                params: &params_val,
                outcome,
            });
        let guidance_en = build_rule_guidance_en(&RuleGuidanceEnInput {
            rule_id: &rule_id,
            title_en,
            description_en,
            resource_type: &resource_type,
            evaluated_properties,
            remediation_action,
            check_logic_ref: check_ref,
            params: &params_val,
            outcome,
        });

        let baseline_outcomes = match outcome {
            Some(o) => json!({
                "evaluated": true,
                "violated": o.violated,
                "compliant": o.compliant,
                "abstained": o.abstained,
                "total_evaluated": o.violated + o.compliant + o.abstained,
                "sample_violated_resources": o.sample_violated
            }),
            None => json!({
                "evaluated": false,
                "violated": 0,
                "compliant": 0,
                "abstained": 0,
                "total_evaluated": 0,
                "sample_violated_resources": [],
                "not_evaluated_reason_ko": catalog_rule_not_evaluated_reason_ko(entry)
            }),
        };

        let updated_by = ov
            .and_then(|o| o.get("updated_by"))
            .and_then(Value::as_str)
            .unwrap_or(if mandatory_active {
                "mandatory-policy"
            } else {
                "catalog-projection"
            });
        let reason = ov
            .and_then(|o| o.get("reason"))
            .and_then(Value::as_str)
            .unwrap_or(if mandatory_active {
                "긴급·높음 심각도 필수 활성화 정책"
            } else {
                "운영 규칙 기준 동기화"
            });

        let summary_ko = if !description_ko.trim().is_empty() {
            description_ko.trim().to_string()
        } else {
            benefit_ko.clone()
        };

        let condition_display = if !check_logic_body.trim().is_empty() {
            check_logic_body.to_string()
        } else if !check_ref.is_empty() {
            format!(
                "kind: {check_logic_kind}\nreference: {check_ref}\nresource_type: {resource_type}\nseverity: {severity}\nmandatory_active: {mandatory_active}"
            )
        } else {
            format!(
                "rule_id: {rule_id}\nresource_type: {resource_type}\nseverity: {severity}\nmandatory_active: {mandatory_active}"
            )
        };

        let obs_agent = infer_observing_agent(category, source);
        let type_hints = vec![entry.resource_type_raw.clone(), resource_type.clone()];
        let (ev_flag, v_refs, c_refs, a_refs, v_cnt, c_cnt, a_cnt, ts_secs) = match outcome {
            Some(o) => (
                true,
                o.sample_violated.as_slice(),
                o.sample_compliant.as_slice(),
                o.sample_abstained.as_slice(),
                o.violated,
                o.compliant,
                o.abstained,
                o.last_updated_secs,
            ),
            None => (false, &[][..], &[][..], &[][..], 0, 0, 0, 0),
        };
        let obs_ev = build_observation_evidence_json(
            &onto_index,
            &type_hints,
            ev_flag,
            v_refs,
            c_refs,
            a_refs,
            v_cnt,
            c_cnt,
            a_cnt,
            obs_agent,
            ts_secs,
            res_cap,
            None,
        );

        if summary_only {
            rules.push(json!({
                "id": rule_id,
                "rule_id": rule_id,
                "title": title_ko,
                "title_ko": title_ko,
                "title_en": title_en,
                "summary": utf8_truncate(&summary_ko, 180),
                "category": category,
                "severity": severity,
                "origin": if enabled { "active" } else { origin },
                "source": source,
                "resource_type": resource_type,
                "remediation_action": remediation_action,
                "baseline_outcomes": baseline_outcomes,
                "observation_evidence": obs_ev,
                "findings_24h": finding_facts::outcome_violations(outcome),
                "mode": mode,
                "enabled": enabled,
                "mandatory_active": mandatory_active,
                "evaluator_available": evaluator_available,
                "input_not_collected": entry.input_not_collected(),
                "detect_only": entry.detect_only(),
                "can_deactivate": can_deactivate,
                "detail_loaded": false
            }));
        } else {
            rules.push(json!({
                "id": rule_id,
                "rule_id": rule_id,
                "title": title_ko,
                "title_ko": title_ko,
                "title_en": title_en,
                "description_ko": description_ko,
                "description_en": description_en,
                "summary": summary_ko,
                "category": category,
                "severity": severity,
                "origin": if enabled { "active" } else { origin },
                "raw_origin": origin,
                "source": source,
                "resource_type": resource_type,
                "remediates": remediation_action,
                "remediation_action": remediation_action,
                "remediation_template_ref": remediation_template_ref,
                "evaluated_properties": evaluated_properties,
                "trigger_signals": trigger_signals,
                "check_logic_kind": check_logic_kind,
                "check_logic_ref": check_ref,
                "check_logic_body": check_logic_body,
                "condition": condition_display,
                "parameters": params_val,
                "source_url": source_url,
                "current_state_ko": current_state_ko,
                "recommended_config_ko": recommended_config_ko,
                "benefit_ko": benefit_ko,
                "verify_ko": verify_ko,
                "current_state_en": guidance_en.current_state,
                "recommended_config_en": guidance_en.recommended_config,
                "benefit_en": guidance_en.benefit,
                "verify_en": guidance_en.verify,
                "baseline_outcomes": baseline_outcomes,
                "observation_evidence": obs_ev,
                "findings_24h": finding_facts::outcome_violations(outcome),
                "mode": mode,
                "enabled": enabled,
                "mandatory_active": mandatory_active,
                "evaluator_available": evaluator_available,
                "input_not_collected": entry.input_not_collected(),
                "detect_only": entry.detect_only(),
                "can_deactivate": can_deactivate,
                "activation_updated_by": updated_by,
                "activation_reason": reason,
                "activation_policy": if mandatory_active { "mandatory_critical_high" } else { "operator_configurable" },
                "detail_loaded": true
            }));
        }
    }

    let (lim, off) = (page_limit, page_offset);
    if detected_only {
        finding_facts::sort_by_severity_and_violations(&mut rules);
        rules = rules.into_iter().skip(off).take(lim).collect();
    }

    let security_category_total = snap
        .details
        .iter()
        .filter(|d| d.category_lower.contains("security"))
        .count() as u64
        + sub_shield_total;
    let no_evaluator_total = snap.details.iter().filter(|rule| !rule.has_evaluator()).count() as u64;
    let is_on = |rule: &&CachedRuleDetail| rule.activation(override_of(rule)).enabled;
    let input_not_collected_total =
        snap.details.iter().filter(is_on).filter(|rule| rule.input_not_collected()).count() as u64;
    let shield_result_total = sub_shield_all
        .iter()
        .filter(|rule| shield_outcomes.get(&rule.signature_id).is_some_and(|o| o.evaluated))
        .count() as u64;
    let catalog_result_total = snap
        .details
        .iter()
        .filter(is_on)
        .filter(|rule| !rule.input_not_collected() && outcomes_map.contains_key(&rule.rule_id))
        .count() as u64;
    let mut detected_by_severity = std::collections::BTreeMap::<String, u64>::new();
    let detected_shield = sub_shield_all
        .iter()
        .filter(|r| finding_facts::shield_rule_detected(shield_outcomes.get(&r.signature_id)))
        .map(|r| r.severity.to_ascii_lowercase());
    let detected_catalog = snap
        .details
        .iter()
        .filter(is_on)
        .filter(|rule| finding_facts::catalog_rule_detected(rule, true, &outcomes_map))
        .map(|rule| rule.severity_lower.clone());
    for severity in detected_shield.chain(detected_catalog) {
        *detected_by_severity.entry(severity).or_default() += 1;
    }
    let detected_total: u64 = detected_by_severity.values().sum();
    // Azure Policy and Defender report findings of rules that this list does not hold.
    let detected_outside_total = {
        let listed: std::collections::HashSet<&str> = snap
            .details
            .iter()
            .map(|rule| rule.rule_id.as_str())
            .chain(sub_shield_all.iter().map(|rule| rule.id.as_str()))
            .collect();
        outcomes_map
            .iter()
            .filter(|(rule_id, o)| o.violated > 0 && !listed.contains(rule_id.as_str()))
            .count()
    };
    let has_more = off.saturating_add(rules.len()) < (filtered_total as usize);
    let mut payload = json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "view": if summary_only { "summary" } else { "full" },
        "mandatory_severities": ["critical", "high"],
        "total": total_all,
        "filtered_total": filtered_total,
        "limit": lim,
        "offset": off,
        "has_more": has_more,
        "facets": {
            "by_origin": {
                "active": origin_active_raw,
                "collected": origin_collected_raw,
                "subscription_shield": sub_shield_total,
                "candidate": candidate_matched_cnt,
                "raw_active": origin_active_raw,
                "raw_collected": origin_collected_raw
            },
            "by_category": {
                "security": security_category_total
            },
            "by_severity": {
                "critical": critical_count,
                "high": high_count,
                "medium": medium_count,
                "low": low_count
            },
            "detected_by_severity": detected_by_severity
        },
        "summary": {
            "total": total_all,
            "mandatory_count": mandatory_total,
            "locked_mandatory_count": sub_shield_locked,
            "subscription_shield_total": sub_shield_total,
            "subscription_shield_rule_count": sub_shield_total,
            "enabled_count": enabled_total,
            "disabled_count": disabled_total,
            // Rules that are on and whose input is collected, and how many of them have a result.
            "evaluated_count": enabled_total.saturating_sub(input_not_collected_total),
            "with_result_count": catalog_result_total + shield_result_total,
            "detected_count": detected_total,
            "detected_outside_catalog_count": detected_outside_total,
            "input_not_collected_count": input_not_collected_total,
            "no_evaluator_count": no_evaluator_total
        },
        "rules": rules
    });
    if !summary_only {
        if let Some(obj) = payload.as_object_mut() {
            let items_clone = obj.get("rules").cloned().unwrap_or_else(|| json!([]));
            obj.insert("items".to_string(), items_clone);
        }
    }
    payload
}

pub async fn fetch_rule_detail(db: &DbHandle, rule_id: &str) -> Value {
    fetch_rule_detail_with_outcomes(db, rule_id, None).await
}

pub async fn fetch_rule_detail_with_outcomes(
    db: &DbHandle,
    rule_id: &str,
    injected_shield_outcomes: Option<
        &std::collections::HashMap<String, SubscriptionShieldLiveRuleOutcome>,
    >,
) -> Value {
    if let Some(shield_rule) = find_subscription_shield_rule(rule_id) {
        let (shield_outcomes, onto_index) = tokio::join!(
            resolve_shield_outcomes(db, injected_shield_outcomes),
            load_governance_ontology_index(db),
        );
        let so_opt = shield_outcomes.get(&shield_rule.signature_id);
        let mut rule_val = render_subscription_shield_rule_json(shield_rule, false, so_opt);
        let hints = vec![shield_rule.resource_type.clone()];
        let (ev_flag, v_refs, v_cnt, c_cnt, a_cnt, ts_secs) = match so_opt {
            Some(o) if o.evaluated => (
                true,
                o.sample_violated_resources.as_slice(),
                i64::try_from(o.violated).unwrap_or(0),
                i64::try_from(o.compliant).unwrap_or(0),
                i64::try_from(o.abstained).unwrap_or(0),
                (o.observed_at_ms.max(0) as u64) / 1000,
            ),
            _ => (false, &[][..], 0, 0, 0, 0),
        };
        let obs_ev = build_observation_evidence_json(
            &onto_index,
            &hints,
            ev_flag,
            v_refs,
            &[],
            &[],
            v_cnt,
            c_cnt,
            a_cnt,
            "fdai.pantheon.forseti",
            ts_secs,
            25,
            None,
        );
        if let Some(obj) = rule_val.as_object_mut() {
            obj.insert("observation_evidence".to_string(), obs_ev);
        }
        return json!({
            "measurement_status": "measured",
            "source": "subscription-security-catalog",
            "rule": rule_val
        });
    }
    let res = fetch_rules_filtered_view(
        db,
        None,
        Some(rule_id),
        None,
        None,
        None,
        None,
        Some(10),
        Some(0),
        false,
    )
    .await;
    if res.get("measurement_status").and_then(Value::as_str) != Some("measured") {
        return res;
    }
    let found = res
        .get("rules")
        .and_then(Value::as_array)
        .and_then(|arr| {
            arr.iter()
                .find(|r| r.get("id").and_then(Value::as_str) == Some(rule_id))
        })
        .cloned();
    match found {
        Some(rule) => json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "rule": rule
        }),
        None => json!({
            "measurement_status": "measured",
            "source": "postgres-direct",
            "rule": Value::Null,
            "uncatalogued_finding": finding_facts::uncatalogued_finding(db, rule_id).await
        }),
    }
}

pub(super) const RULE_VERIFY_REQUESTS_KV_KEY: &str =
    "operator-state:governance:rule-verify-requests";
pub(super) const MAX_RULE_VERIFY_REQUESTS: usize = 128;

pub(super) static RULE_VERIFY_WRITE_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub async fn request_rule_agent_verification(
    db: &DbHandle,
    rule_id: &str,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let rid = rule_id.trim();
    if rid.is_empty()
        || rid.len() > 160
        || !rid
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
    {
        return Err((
            400,
            json!({ "code": "invalid_rule_id", "message": "Invalid rule ID format." }),
        ));
    }
    if !db.is_configured() {
        return Err((
            503,
            json!({ "code": "postgres_unconfigured", "message": "PostgreSQL ledger is not configured." }),
        ));
    }
    if !db.mutations_allowed() {
        return Err((
            403,
            json!({ "code": "db_writes_disabled", "message": "Cannot record agent verification requests in read-only mode." }),
        ));
    }
    let detail = fetch_rule_detail(db, rid).await;
    if detail.get("rule").is_none_or(Value::is_null) {
        return Err((
            404,
            json!({ "code": "rule_not_found", "message": "Requested operating rule was not found." }),
        ));
    }
    let obs_ev = detail
        .pointer("/rule/observation_evidence")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let assigned_agent = obs_ev
        .get("observed_by_agent")
        .and_then(Value::as_str)
        .unwrap_or("fdai.pantheon.forseti")
        .to_string();
    let now_iso = format_utc_now_iso();

    let _guard = RULE_VERIFY_WRITE_LOCK
        .get_or_init(|| tokio::sync::Mutex::new(()))
        .lock()
        .await;
    let load_sql = format!(
        "SELECT value::text FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(RULE_VERIFY_REQUESTS_KV_KEY)
    );
    let mut requests_map: Map<String, Value> = db
        .query_single_readonly(&load_sql)
        .await
        .ok()
        .and_then(|qr| qr.rows.first().map(|r| cell_str(r, 0)))
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|v| v.get("requests").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    if !requests_map.contains_key(rid) && requests_map.len() >= MAX_RULE_VERIFY_REQUESTS {
        if let Some(oldest_k) = requests_map.keys().next().cloned() {
            requests_map.remove(&oldest_k);
        }
    }
    let req_entry = json!({
        "rule_id": rid,
        "assigned_agent": assigned_agent,
        "requested_by": utf8_truncate(actor.trim(), 96),
        "requested_at": now_iso,
        "status": "queued_for_agent_observation",
        "execution_authority": false
    });
    requests_map.insert(rid.to_string(), req_entry.clone());
    let doc = json!({
        "schema_version": "1.0.0",
        "updated_at": now_iso,
        "request_count": requests_map.len(),
        "requests": requests_map
    });
    db.execute_audited_kv_mutation(
        RULE_VERIFY_REQUESTS_KV_KEY,
        &doc.to_string(),
        actor,
        "governance.rule.verify.requested",
        idempotency_key,
    )
    .await
    .map_err(|_| {
        (
            500,
            json!({ "code": "rule_verify_persist_failed", "message": "Failed to record agent verification request." }),
        )
    })?;
    Ok(json!({
        "persisted": true,
        "execution_authority": false,
        "request": req_entry,
        "observation_evidence": obs_ev
    }))
}

pub async fn fetch_rules_findings_summary(db: &DbHandle) -> Value {
    let finding_sql = "SELECT count(*) FROM ontology_finding WHERE state = 'open'";
    let audit_sql = "SELECT \
        count(*) FILTER (WHERE action_kind = 'control_loop.compliant'), \
        count(*) FILTER (WHERE action_kind = 'control_loop.abstain'), \
        count(*) FILTER (WHERE action_kind = 'measurement.control_loop.v1'), \
        count(*) FILTER (WHERE action_kind IN ('mimir.rule-source.observed', 'control_loop.t0_evaluate')) \
        FROM audit_log";
    let (f_res, a_res, r_res, outcomes_map) = tokio::join!(
        db.query_single_readonly(finding_sql),
        db.query_single_readonly(audit_sql),
        load_rule_catalog_snapshot(db),
        load_baseline_outcomes(db),
    );
    let (Ok(fq), Ok(aq), Ok(rsnap)) = (f_res, a_res, r_res) else {
        return db.not_measured(
            "governance",
            "/api/v1/governance/rules/findings-summary",
            "postgres_unreachable",
        );
    };
    let finding_count = fq.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let compliant = aq.rows.first().and_then(|r| cell_i64(r, 0)).unwrap_or(0);
    let abstain = aq.rows.first().and_then(|r| cell_i64(r, 1)).unwrap_or(0);
    let evaluated_events = aq.rows.first().and_then(|r| cell_i64(r, 2)).unwrap_or(0);
    let source_observed = aq.rows.first().and_then(|r| cell_i64(r, 3)).unwrap_or(0);
    let sub_shield_total = load_subscription_security_operational_rules().len() as u64;
    let total_rules = rsnap.details_total + sub_shield_total;
    let mandatory_rules = rsnap.details_mandatory + sub_shield_total;
    let active_rules = (mandatory_rules + rsnap.details_non_mandatory_active).min(total_rules);
    let mut counts_map = serde_json::Map::new();
    for (rid, out) in outcomes_map.iter() {
        // An evaluation that only abstained decided nothing, so it has no count.
        if let Some(violated) = finding_facts::decided_violations(out.violated, out.compliant) {
            counts_map.insert(rid.clone(), json!(violated));
        }
    }

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "evaluated": evaluated_events > 0 || !counts_map.is_empty(),
        "ontology_finding_count": finding_count,
        "evaluated_events": evaluated_events,
        "compliant_events": compliant,
        "abstain_events": abstain,
        "rule_source_observations": source_observed,
        "total_rules": total_rules,
        "mandatory_rules": mandatory_rules,
        "active_rules": active_rules,
        "counts": Value::Object(counts_map)
    })
}

/// Whether the catalog holds `rule_id` as a rule that FDAI cannot evaluate.
async fn lacks_evaluator(db: &DbHandle, rule_id: &str) -> bool {
    load_rule_catalog_snapshot(db).await.is_ok_and(|snap| {
        snap.details.iter().any(|rule| rule.rule_id == rule_id && !rule.has_evaluator())
    })
}

pub async fn update_rule_activation(
    db: &DbHandle,
    rule_id: &str,
    enabled: bool,
    severity: &str,
    actor: &str,
    reason: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    // Non-overridable Subscription Shield rule lock (enforced before DB even if caller spoofs severity)
    if let Some(shield_rule) = find_subscription_shield_rule(rule_id) {
        if !enabled {
            let (err_code, msg) = if shield_rule.locked_mandatory {
                (
                    "locked_constitutional_floor",
                    "This subscription security guard rule is a locked constitutional safety floor and cannot be disabled or exempted.",
                )
            } else {
                (
                    "mandatory_severity_locked",
                    "Critical and High severity subscription security guard rules cannot be disabled; only time-bounded HIL exemptions are permitted.",
                )
            };
            return Err((
                409,
                json!({
                    "error": "mandatory_severity_cannot_be_disabled",
                    "code": err_code,
                    "message": msg,
                    "rule_id": shield_rule.id,
                    "severity": shield_rule.severity,
                    "mandatory_active": true,
                    "locked_mandatory": shield_rule.locked_mandatory,
                    "exemption_allowed": shield_rule.exemption_allowed,
                    "can_deactivate": false
                }),
            ));
        }
    }
    // Turning on a rule that nothing evaluates would only look like protection.
    if enabled && db.is_configured() && lacks_evaluator(db, rule_id).await {
        return Err((
            409,
            json!({
                "error": "rule_has_no_evaluator",
                "code": "rule_has_no_evaluator",
                "message": "FDAI has no evaluator for this rule. Assign the policy in Azure Policy to check it.",
                "rule_id": rule_id,
                "can_deactivate": false
            }),
        ));
    }
    let db_severity = if db.is_configured() {
        fetch_rule_severity(db, rule_id).await
    } else {
        None
    };
    let effective_severity = db_severity.as_deref().unwrap_or(severity);
    if (is_mandatory_rule_severity(severity) || is_mandatory_rule_severity(effective_severity))
        && !enabled
    {
        return Err((
            409,
            json!({
                "error": "mandatory_severity_cannot_be_disabled",
                "code": "mandatory_severity_locked",
                "message": "Critical and High severity operating rules are mandatory and cannot be disabled.",
                "rule_id": rule_id,
                "severity": effective_severity,
                "mandatory_active": true,
                "can_deactivate": false
            }),
        ));
    }
    let mandatory_active = is_mandatory_rule_severity(effective_severity);
    let payload = json!({
        "schema_version": "1.0.0",
        "mandatory_severities": ["critical", "high"],
        "rule_id": rule_id,
        "enabled": enabled,
        "mode": if enabled { "Shadow" } else { "Disabled" },
        "mandatory_active": mandatory_active,
        "severity": effective_severity,
        "reason": reason,
        "updated_by": actor
    });
    let key = format!("operator-state:governance:rule-activation:{rule_id}");
    match db
        .execute_audited_kv_mutation(
            &key,
            &payload.to_string(),
            actor,
            "rule.activation.updated",
            idempotency_key,
        )
        .await
    {
        Ok(res) => {
            invalidate_rule_overrides_cache();
            Ok(json!({
                "persisted": true,
                "pg_persisted": true,
                "rule_id": rule_id,
                "enabled": enabled,
                "severity": effective_severity,
                "mandatory_active": is_mandatory_rule_severity(effective_severity),
                "can_deactivate": !is_mandatory_rule_severity(effective_severity),
                "receipt": res
            }))
        }
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v1/governance/rules/activation",
                &reason_code,
            ),
        )),
    }
}

pub async fn fetch_mandatory_rule_counts(db: &DbHandle) -> Option<(u64, u64)> {
    let snap = load_rule_catalog_snapshot(db).await.ok()?;
    let total = snap.rules_mandatory.max(0) as u64;
    let newly_enforced = snap.rules_mandatory_not_active;
    Some((total, newly_enforced))
}

pub async fn enforce_mandatory_rules(
    db: &DbHandle,
    actor: &str,
    idempotency_key: &str,
) -> Result<Value, (u16, Value)> {
    let (mandatory_count, newly_enforced) = match fetch_mandatory_rule_counts(db).await {
        Some(pair) => pair,
        None => {
            return Err((
                503,
                db.not_measured(
                    "governance",
                    "/api/v1/governance/rules/enforce-mandatory",
                    "postgres_unreachable",
                ),
            ));
        }
    };
    let payload = json!({
        "schema_version": "1.0.0",
        "mandatory_severities": ["critical", "high"],
        "mandatory_rule_count": mandatory_count,
        "enforced_count": newly_enforced,
        "updated_by": actor
    });
    match db
        .execute_audited_kv_mutation(
            "operator-state:governance:rule-activations:mandatory-sync",
            &payload.to_string(),
            actor,
            "rule.activation.enforce_mandatory",
            idempotency_key,
        )
        .await
    {
        Ok(res) => {
            invalidate_rule_overrides_cache();
            Ok(json!({
                "persisted": true,
                "pg_persisted": true,
                "mandatory_severities": ["critical", "high"],
                "mandatory_rule_count": mandatory_count,
                "enforced_count": newly_enforced,
                "receipt": res
            }))
        }
        Err(reason_code) => Err((
            503,
            db.not_measured(
                "governance",
                "/api/v1/governance/rules/enforce-mandatory",
                &reason_code,
            ),
        )),
    }
}

pub(super) const MAX_EXEMPTION_TTL_MS: i64 = 90 * 24 * 60 * 60 * 1000;

#[cfg(test)]
mod detected_pg_tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn the_detected_filter_pages_the_violated_rules_of_both_catalogs() {
        let graph = TestGraph::create("detected_rules", &[], &[]).await;
        let rule = |id: &str, severity: &str, kind: &str| {
            json!({ "id": id, "severity": severity, "origin": "active", "category": "security",
                    "check_logic": { "kind": kind } })
        };
        let rules = json!({ "rules": [], "details": {
            "bad-low": rule("bad-low", "low", "rego"),
            "bad-high": rule("bad-high", "high", "rego"),
            "fine": rule("fine", "high", "rego"),
            "no-result": rule("no-result", "high", "rego"),
            "reference": rule("reference", "high", "text"),
            "off": { "id": "off", "severity": "low", "origin": "collected", "check_logic": { "kind": "rego" } }
        }});
        graph
            .run(&format!(
                "CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 INSERT INTO state_kv VALUES ('{RULE_LIST_KV_KEY}', '{rules}'); \
                 INSERT INTO state_kv SELECT 'baseline-evaluation:outcomes:fine', \
                   '{{\"rule_ref\": \"fine\", \"resource_ref\": \"a\", \"outcome\": \"compliant\"}}'; \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at) \
                   SELECT rule, 'a', 'high', 'open', now() FROM unnest(ARRAY['bad-low', 'bad-high', \
                     'reference', 'off', 'azure-policy.outside']) AS t(rule)"
            ))
            .await;
        let shield = load_subscription_security_operational_rules();
        let critical = shield.iter().find(|r| r.severity == "critical").expect("a critical guard rule");
        let outcomes = std::collections::HashMap::from([(
            critical.signature_id.clone(),
            SubscriptionShieldLiveRuleOutcome { evaluated: true, violated: 2, ..Default::default() },
        )]);
        let page = async |filter: &str, search: Option<&str>, limit: usize, offset: usize| {
            fetch_rules_filtered_view_with_outcomes(
                &graph.db, Some(filter), search, None, None, None, None,
                Some(limit), Some(offset), true, Some(&outcomes),
            )
            .await
        };
        let ids = |answer: &Value| -> Vec<String> {
            let rules = answer["rules"].as_array().expect("rules");
            rules.iter().map(|r| r["id"].as_str().expect("id").to_string()).collect()
        };
        let first = page("detected", None, 2, 0).await;
        let second = page("detected", None, 2, 2).await;
        let found = page("detected", Some("bad-low"), 20, 0).await;
        let enforced = page("detected|mode:enforce", None, 20, 0).await;
        let all = page("all", None, 1, 0).await;
        graph.remove().await;

        assert_eq!(ids(&first), [critical.id.as_str(), "bad-high"]);
        assert_eq!((&first["filtered_total"], &first["has_more"]), (&json!(3), &json!(true)));
        assert_eq!(ids(&second), ["bad-low"]);
        assert_eq!((&second["offset"], &second["has_more"]), (&json!(2), &json!(false)));
        assert_eq!(ids(&found), ["bad-low"]);
        assert!(ids(&enforced).contains(&"bad-high".to_string()));
        // The counts describe the whole list, whatever page or filter was asked for.
        for answer in [&first, &found, &all] {
            assert_eq!(answer["summary"]["detected_count"], 3);
            assert_eq!(answer["facets"]["detected_by_severity"], json!({ "critical": 1, "high": 1, "low": 1 }));
        }
        assert_eq!(all["filtered_total"], json!(shield.len() + 6));
        assert_eq!(all["summary"]["detected_outside_catalog_count"], 1);
    }
}
