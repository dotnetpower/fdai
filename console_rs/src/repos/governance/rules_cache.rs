// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Submodule `rules_cache` split from `repos::governance` for SRP compliance.

#[allow(unused_imports)]
use super::*;

pub(super) const RULE_LIST_KV_KEY: &str = "operator-projection:workflow:rule.list";
pub(super) const MAX_RULE_LIST_JSON_BYTES: usize = 64 * 1024 * 1024;
// Keep every PGv3 DataRow frame safely below PG_MAX_FRAME_BYTES (16 MiB):
// 2,000,000 Unicode chars <= 8,000,000 UTF-8 bytes even in worst-case 4-byte code points.
pub(super) const RULE_LIST_CHUNK_CHARS: usize = 2_000_000;
pub(super) const MAX_RULE_FILTER_QUERY_LEN: usize = 128;

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    let opt = <Option<T> as serde::Deserialize>::deserialize(deserializer)?;
    Ok(opt.unwrap_or_default())
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawRuleBrief {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) severity: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) origin: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) check_logic: RawCheckLogic,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawExplanationDetails {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) title_ko: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) description_ko: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) remediation_action: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) evaluated_properties: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) trigger_signals: String,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawExplanation {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) title: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) description: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) details: RawExplanationDetails,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawAppliesTo {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) resource_types: Vec<String>,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawRemediation {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) template_ref: String,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawCheckLogic {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) kind: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) reference: String,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawProvenance {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) source_url: String,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawRuleDetail {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) rule_id: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) category: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) severity: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) origin: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) source: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) resource_type: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) remediates: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) check_logic_body: String,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) explanation: RawExplanation,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) applies_to: RawAppliesTo,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) remediation: RawRemediation,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) check_logic: RawCheckLogic,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) provenance: RawProvenance,
    #[serde(default)]
    pub(super) parameters: Option<Value>,
}

#[derive(serde::Deserialize, Default)]
pub(super) struct RawRuleListDoc {
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) rules: Vec<RawRuleBrief>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub(super) details: HashMap<String, RawRuleDetail>,
}

#[derive(Clone, Debug)]
pub(super) struct CachedRuleDetail {
    pub(super) rule_id: String,
    pub(super) title_ko: String,
    pub(super) title_en: String,
    pub(super) description_ko: String,
    pub(super) description_en: String,
    pub(super) category: String,
    pub(super) category_lower: String,
    pub(super) severity: String,
    pub(super) severity_lower: String,
    pub(super) origin: String,
    pub(super) source: String,
    pub(super) source_lower: String,
    pub(super) resource_type_raw: String,
    pub(super) remediation_action: String,
    pub(super) remediation_template_ref: String,
    pub(super) check_logic_kind: String,
    pub(super) check_ref: String,
    pub(super) check_logic_body: String,
    pub(super) source_url: String,
    pub(super) evaluated_properties: String,
    pub(super) trigger_signals: String,
    pub(super) params_val: Value,
    pub(super) search_blob_lower: String,
}

/// Whether FDAI can evaluate a rule. Forseti loads only `rego` rules, which is also the kind of a
/// rule that names none. An `expression` rule names an Azure Policy definition that only Azure
/// evaluates. Any other kind is reference only, so it is never active, whatever its severity.
pub(super) fn rule_has_evaluator(check_logic_kind: &str) -> bool {
    let kind = check_logic_kind.trim();
    kind.is_empty() || kind.eq_ignore_ascii_case("rego")
}

/// How a catalog rule runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RuleActivation {
    /// Critical and high rules run from the start. A person can still turn one off.
    pub(super) mandatory: bool,
    pub(super) enabled: bool,
    pub(super) mode: &'static str,
}

impl CachedRuleDetail {
    pub(super) fn has_evaluator(&self) -> bool {
        rule_has_evaluator(&self.check_logic_kind)
    }

    /// Forseti loads the rule but always abstains, because nothing collects the value it judges.
    pub(super) fn input_not_collected(&self) -> bool {
        self.has_evaluator() && fdai_agents::rule::uncollected_input(&self.rule_id).is_some()
    }

    /// The rule finds a violation, but the executor cannot make the change that it proposes.
    pub(super) fn detect_only(&self) -> bool {
        let (action, kind) = (&self.remediation_action, &self.resource_type_raw);
        self.has_evaluator() && !fdai_agents::change::carries_out(action, kind, &self.params_val)
    }

    /// Whether somebody saw the change of this rule work on Azure.
    pub(super) fn proof(&self) -> Value {
        if self.detect_only() {
            return Value::Null;
        }
        fdai_agents::proof::of_rule(&self.remediation_action, &self.resource_type_raw)
    }

    /// `override_enabled` is what an operator stored for this rule.
    pub(super) fn activation(&self, override_enabled: Option<bool>) -> RuleActivation {
        let evaluated = self.has_evaluator();
        let in_catalog = self.origin == "active";
        let mandatory = evaluated && is_mandatory_rule_severity(&self.severity_lower);
        let enabled = evaluated && override_enabled.unwrap_or(in_catalog || mandatory);
        let mode = match (enabled, in_catalog || mandatory) {
            (true, true) => "Enforce",
            (true, false) => "Shadow",
            (false, _) => "Disabled",
        };
        RuleActivation { mandatory, enabled, mode }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct RuleCatalogSnapshot {
    pub(super) version_key: String,
    pub(super) details: Vec<CachedRuleDetail>,
    pub(super) severity_by_detail_key: HashMap<String, String>,
    pub(super) details_total: u64,
    pub(super) details_mandatory: u64,
    pub(super) details_non_mandatory_active: u64,
    pub(super) details_origin_active: u64,
    pub(super) details_origin_collected: u64,
    pub(super) details_critical: u64,
    pub(super) details_high: u64,
    pub(super) details_medium: u64,
    pub(super) details_low: u64,
    pub(super) details_msrc_cnt: i64,
    pub(super) details_security_cnt: i64,
    pub(super) details_active_security_cnt: i64,
    pub(super) details_kube_bench_cnt: i64,
    pub(super) details_azure_policy_cnt: i64,
    pub(super) details_mcsb_cnt: i64,
    pub(super) rules_total: i64,
    pub(super) rules_mandatory: i64,
    pub(super) rules_active: i64,
    pub(super) rules_mandatory_not_active: u64,
}

pub(super) static RULE_CATALOG_SNAPSHOT_CACHE: OnceLock<RwLock<Option<Arc<RuleCatalogSnapshot>>>> =
    OnceLock::new();
pub(super) static RULE_CATALOG_REFRESH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

#[derive(Clone, Debug)]
pub(super) struct CachedFrameworkControl {
    pub(super) control_id: String,
    pub(super) raw_id: String,
    pub(super) title: String,
    pub(super) area: String,
    pub(super) severity: String,
    pub(super) rationale: String,
    pub(super) source_url: String,
    pub(super) owner_slot: String,
    pub(super) satisfaction: String,
    pub(super) enablement: Value,
    pub(super) crosswalk: Value,
    pub(super) rule_ids_val: Value,
    pub(super) search_blob_lower: String,
}

#[derive(Clone, Debug)]
pub(super) struct CachedFrameworkControls {
    pub(super) version_key: String,
    pub(super) controls: Vec<CachedFrameworkControl>,
}

pub(super) static FRAMEWORK_CONTROLS_CACHE: OnceLock<
    RwLock<HashMap<String, Arc<CachedFrameworkControls>>>,
> = OnceLock::new();

pub(super) fn parse_framework_controls_json(
    version_key: String,
    raw_controls_json: &str,
) -> CachedFrameworkControls {
    let mut controls = Vec::new();
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(raw_controls_json) else {
        return CachedFrameworkControls {
            version_key,
            controls,
        };
    };
    controls.reserve(arr.len());
    for v in arr {
        let control_id = v
            .get("control_id")
            .or_else(|| v.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let raw_id = v
            .get("id")
            .or_else(|| v.get("control_id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let title = v
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let area = v
            .get("area")
            .or_else(|| v.get("pillar"))
            .or_else(|| v.get("impact"))
            .or_else(|| v.get("category"))
            .and_then(Value::as_str)
            .unwrap_or("general")
            .to_string();
        // WARA items keep their impact ("High", "Medium", "Low") one level down. The sources of the Cloud
        // Adoption Framework give no severity, so it stays empty.
        let severity = v
            .get("severity")
            .or_else(|| v.get("impact"))
            .or_else(|| v.pointer("/wara/impact"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let rationale = v
            .get("rationale")
            .or_else(|| v.get("description"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let desc_raw = v.get("description").and_then(Value::as_str).unwrap_or("");
        let source_url = v
            .get("source_url")
            .or_else(|| v.pointer("/provenance/source_url"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let owner_slot = v
            .get("owner_slot")
            .or_else(|| v.get("owner"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        // `status` and `lifecycle` say whether the catalogue entry is in use, not whether it is met.
        let satisfaction = v
            .get("satisfaction")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let enablement = v.get("enablement").cloned().unwrap_or_else(|| json!({}));
        let crosswalk = v.get("crosswalk").cloned().unwrap_or_else(|| json!([]));
        let rule_ids_val = v.get("rule_ids").cloned().unwrap_or_else(|| json!([]));
        let search_blob_lower = format!(
            "{}\n{}\n{}\n{}\n{}",
            control_id.to_lowercase(),
            title.to_lowercase(),
            area.to_lowercase(),
            desc_raw.to_lowercase(),
            rationale.to_lowercase(),
        );
        controls.push(CachedFrameworkControl {
            control_id,
            raw_id,
            title,
            area,
            severity,
            rationale,
            source_url,
            owner_slot,
            satisfaction,
            enablement,
            crosswalk,
            rule_ids_val,
            search_blob_lower,
        });
    }
    CachedFrameworkControls {
        version_key,
        controls,
    }
}

pub(super) async fn load_framework_controls_cached(
    db: &DbHandle,
    kv_key: &str,
) -> Result<Arc<CachedFrameworkControls>, String> {
    let ver_sql = format!(
        "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
         FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(kv_key)
    );
    let vres = db.query_single_readonly(&ver_sql).await?;
    let Some(vrow) = vres.rows.first() else {
        return Ok(Arc::new(CachedFrameworkControls {
            version_key: String::from("<missing>"),
            controls: Vec::new(),
        }));
    };
    let version_key = format!(
        "{}|{}|{}",
        cell_str(vrow, 0),
        cell_str(vrow, 1),
        cell_str(vrow, 2)
    );
    let cache = FRAMEWORK_CONTROLS_CACHE.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(guard) = cache.read() {
        if let Some(cached) = guard.get(kv_key) {
            if cached.version_key == version_key {
                return Ok(Arc::clone(cached));
            }
        }
    }
    let fetch_sql = format!(
        "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text, \
         COALESCE((value->'controls')::text, '[]') \
         FROM state_kv WHERE key = {} LIMIT 1",
        pg_quote_literal(kv_key)
    );
    let fres = db.query_single_readonly(&fetch_sql).await?;
    let Some(frow) = fres.rows.first() else {
        return Ok(Arc::new(CachedFrameworkControls {
            version_key: String::from("<missing>"),
            controls: Vec::new(),
        }));
    };
    let loaded_ver = format!(
        "{}|{}|{}",
        cell_str(frow, 0),
        cell_str(frow, 1),
        cell_str(frow, 2)
    );
    let raw_json = cell_str(frow, 3);
    let parsed = Arc::new(parse_framework_controls_json(loaded_ver, &raw_json));
    if let Ok(mut guard) = cache.write() {
        guard.insert(kv_key.to_string(), Arc::clone(&parsed));
    }
    Ok(parsed)
}

pub(super) fn rule_detail_sort_rank(severity_lower: &str, origin: &str) -> u8 {
    if severity_lower == "critical" {
        0
    } else if severity_lower == "high" && origin == "active" {
        1
    } else if severity_lower == "high" {
        2
    } else if origin == "active" {
        3
    } else {
        4
    }
}

pub(super) fn parse_rule_catalog_snapshot(
    version_key: String,
    raw_value_json: &str,
) -> RuleCatalogSnapshot {
    let mut snap = RuleCatalogSnapshot {
        version_key,
        ..Default::default()
    };
    if raw_value_json.len() > MAX_RULE_LIST_JSON_BYTES {
        return snap;
    }
    let Ok(doc) = serde_json::from_str::<RawRuleListDoc>(raw_value_json) else {
        return snap;
    };

    snap.rules_total = doc.rules.len() as i64;
    for elem in &doc.rules {
        let evaluated = rule_has_evaluator(&elem.check_logic.kind);
        let mandatory = evaluated && is_mandatory_rule_severity(&elem.severity);
        if mandatory {
            snap.rules_mandatory += 1;
            if elem.origin != "active" {
                snap.rules_mandatory_not_active += 1;
            }
        }
        if evaluated && elem.origin == "active" {
            snap.rules_active += 1;
        }
    }

    snap.details.reserve(doc.details.len());
    snap.severity_by_detail_key.reserve(doc.details.len());
    for (detail_key, val) in doc.details {
        if !val.severity.is_empty() {
            snap.severity_by_detail_key
                .insert(detail_key, val.severity.clone());
        }
        let sev_low = val.severity.to_ascii_lowercase();
        let evaluated = rule_has_evaluator(&val.check_logic.kind);
        let mandatory = evaluated && is_mandatory_rule_severity(&sev_low);

        snap.details_total += 1;
        if mandatory {
            snap.details_mandatory += 1;
        }
        if val.origin == "active" {
            snap.details_origin_active += 1;
            if evaluated && !mandatory {
                snap.details_non_mandatory_active += 1;
            }
        } else {
            snap.details_origin_collected += 1;
        }
        match sev_low.as_str() {
            "critical" => snap.details_critical += 1,
            "high" => snap.details_high += 1,
            "medium" => snap.details_medium += 1,
            "low" => snap.details_low += 1,
            _ => {}
        }

        let cat_low = val.category.to_lowercase();
        let src_low = val.source.to_lowercase();
        let origin_low = val.origin.to_ascii_lowercase();

        if matches!(
            src_low.as_str(),
            "msrc" | "msrc_csaf" | "csaf" | "security_advisory"
        ) {
            snap.details_msrc_cnt += 1;
        }
        if cat_low == "security" {
            snap.details_security_cnt += 1;
            if origin_low == "active" {
                snap.details_active_security_cnt += 1;
            }
        }
        if src_low.contains("kube") {
            snap.details_kube_bench_cnt += 1;
        }
        if src_low.contains("azure") || src_low.contains("policy") {
            snap.details_azure_policy_cnt += 1;
        }
        if src_low.contains("mcsb") {
            snap.details_mcsb_cnt += 1;
        }

        let rule_id = if !val.id.is_empty() {
            val.id
        } else {
            val.rule_id
        };
        let title_ko = val.explanation.details.title_ko;
        let expl_title_raw = val.explanation.title;
        let title_en = if !expl_title_raw.is_empty() {
            expl_title_raw.clone()
        } else {
            rule_id.clone()
        };
        // The rule file keeps its words, because its approved revision is bound to its exact bytes.
        let description_ko =
            val.explanation.details.description_ko.replace("정책 드리프트 동시 확산", "정책이 동시에 기준과 달라짐");
        let description_en = val.explanation.description;
        let category = if val.category.is_empty() {
            String::from("general")
        } else {
            val.category
        };
        let category_lower = category.to_lowercase();
        let severity = if val.severity.is_empty() {
            String::from("medium")
        } else {
            val.severity
        };
        let origin = if val.origin.is_empty() {
            String::from("collected")
        } else {
            val.origin
        };
        let source = if val.source.is_empty() {
            String::from("catalog")
        } else {
            val.source
        };
        let source_lower = source.to_lowercase();
        let resource_type_raw = if !val.resource_type.is_empty() {
            val.resource_type.clone()
        } else {
            val.applies_to
                .resource_types
                .into_iter()
                .next()
                .unwrap_or_else(|| String::from("azure.resource"))
        };
        let remediation_action = if !val.explanation.details.remediation_action.is_empty() {
            val.explanation.details.remediation_action
        } else {
            val.remediates
        };
        let remediation_template_ref = val.remediation.template_ref;
        let check_logic_kind = if val.check_logic.kind.is_empty() {
            String::from("rego")
        } else {
            val.check_logic.kind
        };
        let check_ref = val.check_logic.reference;
        let check_logic_body: String = val.check_logic_body.chars().take(1800).collect();
        let source_url = val.provenance.source_url;
        let evaluated_properties = val.explanation.details.evaluated_properties;
        let trigger_signals = val.explanation.details.trigger_signals;
        let params_val = val.parameters.unwrap_or_else(|| json!({}));

        let search_blob_lower = format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}",
            rule_id.to_lowercase(),
            title_ko.to_lowercase(),
            description_ko.to_lowercase(),
            expl_title_raw.to_lowercase(),
            val.resource_type.to_lowercase(),
            cat_low,
            src_low,
        );

        snap.details.push(CachedRuleDetail {
            rule_id,
            title_ko,
            title_en,
            description_ko,
            description_en,
            category,
            category_lower,
            severity,
            severity_lower: sev_low,
            origin,
            source,
            source_lower,
            resource_type_raw,
            remediation_action,
            remediation_template_ref,
            check_logic_kind,
            check_ref,
            check_logic_body,
            source_url,
            evaluated_properties,
            trigger_signals,
            params_val,
            search_blob_lower,
        });
    }

    snap.details.sort_by(|a, b| {
        rule_detail_sort_rank(&a.severity_lower, &a.origin)
            .cmp(&rule_detail_sort_rank(&b.severity_lower, &b.origin))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });

    snap
}

pub(super) fn reassemble_chunked_rule_list_rows(
    rows: &[Vec<Option<String>>],
    max_bytes: usize,
) -> Result<Option<(String, String)>, String> {
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let loaded_ver = format!(
        "{}|{}|{}",
        cell_str(first, 0),
        cell_str(first, 1),
        cell_str(first, 2)
    );
    let mut total_bytes: usize = 0;
    for row in rows {
        let part_len = row.get(3).and_then(|c| c.as_deref()).map_or(0, str::len);
        total_bytes = total_bytes.saturating_add(part_len);
        if total_bytes > max_bytes {
            return Err(String::from("rule_catalog_payload_exceeds_limit"));
        }
    }
    let mut raw_json = String::with_capacity(total_bytes);
    for row in rows {
        if let Some(Some(part)) = row.get(3) {
            raw_json.push_str(part);
        }
    }
    Ok(Some((loaded_ver, raw_json)))
}

pub(super) async fn load_rule_catalog_snapshot(
    db: &DbHandle,
) -> Result<Arc<RuleCatalogSnapshot>, String> {
    // Heap-only tuple version probe (no TOAST read, zero PostgreSQL temp spill).
    // Fails closed with Err whenever PostgreSQL is unreachable.
    let version_sql = format!(
        "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
         FROM state_kv \
         WHERE key = {} \
         LIMIT 1",
        pg_quote_literal(RULE_LIST_KV_KEY)
    );
    let vres = db.query_single_readonly(&version_sql).await?;
    let Some(vrow) = vres.rows.first() else {
        return Ok(Arc::new(RuleCatalogSnapshot {
            version_key: String::from("<missing>"),
            ..Default::default()
        }));
    };
    let version_key = format!(
        "{}|{}|{}",
        cell_str(vrow, 0),
        cell_str(vrow, 1),
        cell_str(vrow, 2)
    );

    let cache = RULE_CATALOG_SNAPSHOT_CACHE.get_or_init(|| RwLock::new(None));
    {
        let guard = cache.read().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(cached));
            }
        }
    }

    // Singleflight refresh lock prevents thundering-herd 26MB concurrent detoast/parse spikes.
    let refresh_lock = RULE_CATALOG_REFRESH_LOCK.get_or_init(|| tokio::sync::Mutex::new(()));
    let _refresh_guard = refresh_lock.lock().await;
    {
        let guard = cache.read().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(cached));
            }
        }
    }

    // Fetch the row in bounded character chunks so each PGv3 DataRow stays well under
    // PG_MAX_FRAME_BYTES (16 MiB) while detoasting the JSONB payload only once in a single query.
    let chunk_chars = RULE_LIST_CHUNK_CHARS;
    let chunk_round_up = chunk_chars - 1;
    let fetch_sql = format!(
        "WITH src AS MATERIALIZED ( \
            SELECT current_database()::text AS db_name, \
                   COALESCE(updated_at::text, '') AS upd, \
                   xmin::text AS xid, \
                   value::text AS txt \
            FROM state_kv \
            WHERE key = {} \
            LIMIT 1 \
         ) \
         SELECT src.db_name, src.upd, src.xid, \
                substr(src.txt, ((g.idx - 1) * {chunk_chars}) + 1, {chunk_chars}) \
         FROM src \
         CROSS JOIN LATERAL generate_series( \
             1, \
             GREATEST(1, ((char_length(src.txt) + {chunk_round_up}) / {chunk_chars})) \
         ) AS g(idx) \
         ORDER BY g.idx ASC",
        pg_quote_literal(RULE_LIST_KV_KEY)
    );
    let fres = db.query_single_readonly(&fetch_sql).await?;
    let Some((loaded_ver, raw_json)) =
        reassemble_chunked_rule_list_rows(&fres.rows, MAX_RULE_LIST_JSON_BYTES)?
    else {
        return Ok(Arc::new(RuleCatalogSnapshot {
            version_key: String::from("<missing>"),
            ..Default::default()
        }));
    };
    let parsed = tokio::task::spawn_blocking(move || {
        Arc::new(parse_rule_catalog_snapshot(loaded_ver, &raw_json))
    })
    .await
    .map_err(|e| format!("rule_catalog_parse_join_error:{e}"))?;

    {
        let mut guard = cache.write().unwrap_or_else(|e| e.into_inner());
        *guard = Some(Arc::clone(&parsed));
    }
    Ok(parsed)
}

pub fn spawn_rule_catalog_warmup(db: DbHandle) {
    if !db.is_configured() {
        return;
    }
    tokio::spawn(async move {
        let _ = load_rule_catalog_snapshot(&db).await;
    });
}

#[must_use]
pub fn is_mandatory_rule_severity(severity: &str) -> bool {
    matches!(
        severity.trim().to_ascii_lowercase().as_str(),
        "critical" | "high" | "sev1" | "sev2" | "p0" | "p1" | "긴급" | "높음"
    )
}

pub(super) fn clean_opt(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

pub(super) fn clean_opt_bounded(raw: Option<&str>) -> Option<String> {
    clean_opt(raw)
        .map(|s| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(MAX_RULE_FILTER_QUERY_LEN)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
}

#[must_use]
pub fn ontology_type_label_ko(object_type: &str) -> &'static str {
    match object_type.trim() {
        "AccessGrant" => "접근 권한 부여",
        "AccessRight" => "역할 할당",
        "ResourcePart" => "딸린 항목",
        "AccessGrantRequest" => "접근 권한 요청",
        "ActionOption" => "조치 선택지",
        "ActionRun" => "조치 실행",
        "ActionType" => "조치 유형",
        "AdvisorAlertRule" => "어드바이저 알림 규칙",
        "AdvisorScopeConfig" => "어드바이저 범위 설정",
        "AdvisorScoreSnapshot" => "어드바이저 점수 스냅샷",
        "Agent" => "FDAI 에이전트",
        "Approval" => "승인 기록",
        "ArchitectureConstraint" => "아키텍처 제약",
        "AuthorizationCapability" => "권한 종류",
        "AuthorizationDecision" => "허용 여부 판단",
        "AuthorizationObservation" => "실제 권한 확인 기록",
        "AuthorizationPolicyAssignment" => "권한 정책 적용",
        "AuthorizationRequirement" => "필요한 권한",
        "BenchmarkValidation" => "진단 시험 결과",
        "BriefingRun" => "브리핑 실행",
        "BriefingSubscription" => "브리핑 구독",
        "Budget" => "비용 예산",
        "BusinessCapability" => "비즈니스 역량",
        "BusinessService" => "비즈니스 서비스",
        "CapacityForecast" => "용량 예측",
        "CapacityGraduationRecommendation" => "용량 확장 권장",
        "CausalHypothesis" => "추정 원인",
        "Change" => "변경 사항",
        "ChangeSummary" => "변경 요약",
        "ChangeWindow" => "변경 가능·금지 시간",
        "ConfigurationBaseline" => "기준 설정",
        "ConfigurationDriftCheck" => "설정 변경 점검",
        "ConfigurationDriftEvidence" => "설정이 달라진 근거",
        "ConfigurationDriftFinding" => "기준과 달라진 설정",
        "ControlObjective" => "지켜야 할 목표",
        "Conversation" => "대화 세션",
        "ConversationPolicy" => "대화 정책",
        "CostAnomaly" => "비용 이상 징후",
        "CostObjective" => "비용 목표",
        "CostObservation" => "비용 관측",
        "Decision" => "운영 결정",
        "DecisionCase" => "의사결정 케이스",
        "DiagnosticEvidence" => "진단 근거",
        "DiagnosticFinding" => "진단 탐지",
        "DiagnosticMechanism" => "진단 방법",
        "Environment" => "운영 환경",
        "EquivalenceValidationReceipt" => "동일 여부 확인 결과",
        "EvidenceArtifact" => "근거 자료",
        "EvidenceConflict" => "서로 맞지 않는 근거",
        "ExecutionProfile" => "실행 프로파일",
        "ExpectedEffect" => "예상 효과",
        "Experiment" => "카오스 실험",
        "Finding" => "규칙 탐지 결과",
        "Forecast" => "운영 예측",
        "Framework" => "평가 프레임워크",
        "FrameworkControl" => "보안·운영 표준 항목",
        "HandoffEscalation" => "에스컬레이션 인계",
        "ImpactEnvelope" => "허용된 영향 범위",
        "Incident" => "인시던트",
        "Issue" => "운영 이슈",
        "Observation" => "관측 기록",
        "ObservedOutcome" => "관측 결과",
        "Ownership" => "책임 소유권",
        "Pattern" => "운영 패턴",
        "PolicyArtifact" => "정책 기준 자료",
        "PostTurnReview" => "답변 품질 검토",
        "Principal" => "사용자와 앱 계정",
        "Process" => "운영 프로세스",
        "Property" => "온톨로지 속성",
        "ProspectiveLineage" => "사전 계보 추적",
        "ProviderPermissionSet" => "권한별 Azure 작업 목록",
        "PythonTask" => "스크립트 작업",
        "RecommendationInstance" => "권장 사항 인스턴스",
        "RecommendationRule" => "권장 사항 규칙",
        "RecoveryObjective" => "복구 목표 (RTO/RPO)",
        "RecoveryPlan" => "복구 계획",
        "Resource" => "클라우드 리소스",
        "ResourceClass" => "리소스 분류",
        "ResourceType" => "리소스 유형",
        "ReviewCase" => "검토 건",
        "ReviewCheck" => "검토 점검",
        "Rule" => "운영 규칙",
        "RuleCandidate" => "규칙 후보",
        "RuleObjectiveBinding" => "규칙과 목표 연결",
        "SecurityEvent" => "보안 이벤트",
        "ServiceHealthEvent" => "Azure 서비스 상태 알림",
        "ServiceObjective" => "서비스 목표 (SLO)",
        "ServiceRetirementNotice" => "서비스 종료 공지",
        "Signal" => "수집 신호",
        "SignalType" => "수집 신호 종류",
        "SizingRecommendation" => "크기 조정 권장",
        "Turn" => "대화 턴",
        "UserMemoryFact" => "운영자 메모리",
        "UserPreference" => "사용자 선호 설정",
        "VmTaskRun" => "VM 작업 실행",
        "WorkflowBinding" => "자동화 연결",
        "WorkflowDefinition" => "워크플로 정의",
        "Workload" => "워크로드",
        _ => "온톨로지 객체",
    }
}

#[must_use]
pub fn ontology_type_community(object_type: &str) -> &'static str {
    match object_type.trim() {
        "Resource"
        | "ResourceType"
        | "ResourceClass"
        | "Property"
        | "Environment"
        | "Workload"
        | "BusinessService"
        | "BusinessCapability"
        | "Ownership"
        | "ArchitectureConstraint"
        | "ServiceRetirementNotice" => "infra",
        "Rule"
        | "RuleCandidate"
        | "PolicyArtifact"
        | "Framework"
        | "FrameworkControl"
        | "ControlObjective"
        | "RuleObjectiveBinding"
        | "ConfigurationBaseline"
        | "ConfigurationDriftCheck"
        | "ConfigurationDriftEvidence"
        | "ConfigurationDriftFinding"
        | "EquivalenceValidationReceipt"
        | "Principal"
        | "AccessGrant"
        | "AccessGrantRequest"
        | "AuthorizationCapability"
        | "AuthorizationDecision"
        | "AuthorizationObservation"
        | "AuthorizationPolicyAssignment"
        | "AuthorizationRequirement"
        | "ProviderPermissionSet"
        | "SecurityEvent" => "governance",
        "ActionType" | "ActionOption" | "ActionRun" | "Approval" | "Agent" | "ExecutionProfile"
        | "Process" | "Workflow" | "WorkflowBinding" | "WorkflowDefinition" | "ReviewCase"
        | "ReviewCheck" | "Change" | "ChangeSummary" | "ChangeWindow" | "Decision"
        | "DecisionCase" | "ExpectedEffect" | "Experiment" | "ImpactEnvelope"
        | "HandoffEscalation" | "RecoveryObjective" | "RecoveryPlan" | "PythonTask"
        | "VmTaskRun" | "ProspectiveLineage" => "automation",
        "DiagnosticMechanism"
        | "DiagnosticEvidence"
        | "DiagnosticFinding"
        | "BenchmarkValidation"
        | "Signal"
        | "SignalType"
        | "Finding"
        | "Incident"
        | "Issue"
        | "Observation"
        | "ObservedOutcome"
        | "CausalHypothesis"
        | "EvidenceArtifact"
        | "EvidenceConflict"
        | "Forecast"
        | "CapacityForecast"
        | "Pattern"
        | "ServiceObjective" => "observability",
        "Budget"
        | "CostAnomaly"
        | "CostObjective"
        | "CostObservation"
        | "SizingRecommendation"
        | "CapacityGraduationRecommendation" => "finops",
        "AdvisorAlertRule"
        | "AdvisorScopeConfig"
        | "AdvisorScoreSnapshot"
        | "RecommendationInstance"
        | "RecommendationRule" => "advisor",
        "Conversation"
        | "ConversationPolicy"
        | "Turn"
        | "PostTurnReview"
        | "BriefingRun"
        | "BriefingSubscription"
        | "UserMemoryFact"
        | "UserPreference" => "conversation",
        _ => "ontology",
    }
}

#[must_use]
pub fn is_uuid_like(raw: &str) -> bool {
    let b = raw.trim().as_bytes();
    if b.len() != 36 {
        return false;
    }
    b.iter().enumerate().all(|(idx, ch)| match idx {
        8 | 13 | 18 | 23 => *ch == b'-',
        _ => ch.is_ascii_hexdigit(),
    })
}

#[must_use]
pub fn resource_type_label_ko(raw: &str) -> &'static str {
    let s = raw.trim();
    if s.eq_ignore_ascii_case("resource-group") || s.eq_ignore_ascii_case("resourcegroup") {
        return "리소스 그룹";
    }
    if s.eq_ignore_ascii_case("authorization.role-assignment")
        || s.eq_ignore_ascii_case("role-assignment")
    {
        return "RBAC 역할 할당";
    }
    if s.eq_ignore_ascii_case("anomaly-alert-rule")
        || s.eq_ignore_ascii_case("smartdetectoralertrules")
    {
        return "이상 탐지 알림 규칙";
    }
    if s.eq_ignore_ascii_case("api-gateway") || s.eq_ignore_ascii_case("api-management") {
        return "API 게이트웨이";
    }
    if s.eq_ignore_ascii_case("llm-endpoint") || s.eq_ignore_ascii_case("cognitive-account") {
        return "AI 모델 엔드포인트";
    }
    if s.eq_ignore_ascii_case("compute.container-app-job") {
        return "컨테이너 앱 작업";
    }
    if s.eq_ignore_ascii_case("compute.container-app") {
        return "컨테이너 앱";
    }
    if s.eq_ignore_ascii_case("compute.vm-scale-set") {
        return "가상 머신 확장 집합 (VMSS)";
    }
    if s.eq_ignore_ascii_case("compute.vm") || s.eq_ignore_ascii_case("compute.virtual-machine") {
        return "가상 머신 (VM)";
    }
    if s.eq_ignore_ascii_case("kubernetes-cluster")
        || s.eq_ignore_ascii_case("compute.kubernetes-cluster")
    {
        return "AKS 쿠버네티스 클러스터";
    }
    if s.eq_ignore_ascii_case("kubernetes-node-pool") {
        return "AKS 노드 풀";
    }
    if s.eq_ignore_ascii_case("network.load-balancer") {
        return "로드 밸런서";
    }
    if s.eq_ignore_ascii_case("network.virtual-network") {
        return "가상 네트워크 (VNet)";
    }
    if s.eq_ignore_ascii_case("network.nsg")
        || s.eq_ignore_ascii_case("network.network-security-group")
    {
        return "네트워크 보안 그룹 (NSG)";
    }
    if s.eq_ignore_ascii_case("network.private-endpoint") {
        return "비공개 엔드포인트 (PE)";
    }
    if s.eq_ignore_ascii_case("network.public-ip") {
        return "공용 IP 주소";
    }
    if s.eq_ignore_ascii_case("security.key-vault") || s.eq_ignore_ascii_case("key-vault") {
        return "키 볼트 (Key Vault)";
    }
    if s.eq_ignore_ascii_case("managed-identity") {
        return "관리 ID";
    }
    if s.eq_ignore_ascii_case("database.postgresql")
        || s.eq_ignore_ascii_case("postgresql-flexible")
    {
        return "PostgreSQL 데이터베이스";
    }
    if s.eq_ignore_ascii_case("storage.account") || s.eq_ignore_ascii_case("storage-account") {
        return "스토리지 계정";
    }
    if s.eq_ignore_ascii_case("disk") {
        return "관리 디스크";
    }
    if s.eq_ignore_ascii_case("cache") || s.eq_ignore_ascii_case("cache-redis") {
        return "캐시 서비스";
    }
    if s.eq_ignore_ascii_case("ResourceType") {
        return "리소스 유형";
    }
    ""
}

/// The short names above, then the names the resource list uses. Empty when neither knows the type.
#[must_use]
pub fn ontology_resource_type_label_ko(raw: &str) -> String {
    if raw.trim().to_ascii_lowercase().starts_with("arm.resourcechange.") {
        return "변경 기록".to_string();
    }
    let short = resource_type_label_ko(raw);
    if !short.is_empty() {
        return short.to_string();
    }
    let listed = crate::repos::overview::resource_type_label_ko(raw);
    if listed.eq_ignore_ascii_case(raw.trim()) {
        String::new()
    } else {
        listed
    }
}

#[must_use]
pub fn resolve_ontology_display_name(id: &str, object_type: &str, props: &Value) -> String {
    let pick = |key: &str| -> Option<String> {
        props
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
    };
    let rt_raw = pick("resource_type").unwrap_or_default();
    let rt_ko = ontology_resource_type_label_ko(&rt_raw);
    let format_uuid_label = |uuid_str: &str| -> String {
        let short: String = uuid_str.chars().take(8).collect();
        if let Some(role_name) = pick("role_definition_name").or_else(|| pick("role_name")) {
            return format!("{role_name} · {short}");
        }
        if !rt_ko.is_empty() {
            return format!("{rt_ko} · {short}");
        }
        if id.to_ascii_lowercase().contains("roleassignments/") {
            return format!("RBAC 역할 할당 · {short}");
        }
        format!("{} · {short}", ontology_type_label_ko(object_type))
    };
    // Azure names a role definition with an ID; its real name is a property.
    if rt_raw.eq_ignore_ascii_case("authorization.role-definition") {
        if let Some(role_name) = pick("role_name") {
            return role_name;
        }
    }
    if let Some(name) = pick("name") {
        if let Some(cycle) = name.strip_prefix("Inventory delta cycle ") {
            return format!("변경 기록 {cycle}");
        }
        for (prefix, verb) in [("ARM create ", "생성"), ("ARM update ", "수정"), ("ARM delete ", "삭제")] {
            if let Some(target) = name.strip_prefix(prefix) {
                return format!("{target} {verb}");
            }
        }
        if is_uuid_like(&name) {
            return format_uuid_label(&name);
        }
        return name;
    }
    if let Some(title) = pick("title") {
        if let Some(cid) = pick("control_id") {
            return format!("{cid} · {title}");
        }
        return title;
    }
    if let Some(mech) = pick("mechanism_id") {
        let readable = mech.replace('_', " ");
        if let Some(bench) = pick("benchmark_id") {
            return format!("{bench} · {readable}");
        }
        return readable;
    }
    if pick("provider_type").is_some() {
        let ko = resource_type_label_ko(id);
        if !ko.is_empty() {
            return ko.to_string();
        }
        return id.replace(['-', '_'], " ");
    }
    if let Some(sem) = pick("semantic_id") {
        let short_id = id.strip_prefix("property.").unwrap_or(id);
        return format!("{short_id} ({sem})");
    }
    if let Some(rest) = id.strip_prefix("review-") {
        let short: String = rest.chars().take(8).collect();
        let st = pick("status").unwrap_or_else(|| "open".to_string());
        return format!("검토 건 · {short} ({st})");
    }
    if let Some(rest) = id.strip_prefix("check-") {
        let short: String = rest.chars().take(8).collect();
        let st = pick("status").unwrap_or_else(|| "open".to_string());
        return format!("검토 점검 · {short} ({st})");
    }
    if let Some(rest) = id.strip_prefix("benchmark-validation:") {
        let short: String = rest.chars().take(8).collect();
        return format!("진단 시험 · {short}");
    }
    let stripped = id
        .strip_prefix("rule-objective-binding:")
        .or_else(|| id.strip_prefix("control-objective:"))
        .or_else(|| id.strip_prefix("diagnostic-mechanism:"))
        .or_else(|| id.strip_prefix("framework-control:"))
        .or_else(|| id.strip_prefix("class."))
        .unwrap_or(id);
    let clean = stripped.split('@').next().unwrap_or(stripped);
    if clean.contains('/') {
        if let Some(last) = clean.rsplit('/').next().filter(|s| !s.is_empty()) {
            if is_uuid_like(last) {
                return format_uuid_label(last);
            }
            return last.to_string();
        }
    }
    if is_uuid_like(clean) {
        return format_uuid_label(clean);
    }
    if clean.is_empty() {
        ontology_type_label_ko(object_type).to_string()
    } else {
        let ko = resource_type_label_ko(clean);
        if !ko.is_empty() {
            ko.to_string()
        } else {
            clean.to_string()
        }
    }
}

pub(super) fn extract_sub_and_rg(id: &str, props: &Value) -> (String, String) {
    let mut sub = props
        .get("subscription")
        .or_else(|| props.get("subscription_id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut rg = props
        .get("resource_group")
        .or_else(|| props.get("resourceGroup"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let parts: Vec<&str> = id.split('/').collect();
    if sub.is_empty() {
        if let Some(first) = parts.first() {
            if first.starts_with("scope-") {
                sub = (*first).to_string();
            }
        }
    }
    if rg.is_empty() {
        for pair in parts.windows(2) {
            if let [k, v] = pair {
                if k.eq_ignore_ascii_case("resource-group")
                    || k.eq_ignore_ascii_case("resourcegroups")
                {
                    rg = (*v).to_string();
                    break;
                }
            }
        }
    }
    if sub.is_empty() {
        sub = "Azure".to_string();
    }
    (sub, rg)
}

const RULE_OVERRIDES_CACHE_TTL_SECS: u64 = 20;
const RULE_ACTIVATIONS_KEY: &str = "operator-state:governance:rule-activations";
pub(super) use fdai_http_runtime::rule_switch::RULE_ACTIVATION_KEY_PREFIX;
const MAX_RULE_ACTIVATION_OVERRIDES: usize = 5_000;
static RULE_OVERRIDES_CACHE: OnceLock<RwLock<Option<(u64, Instant, Arc<Map<String, Value>>)>>> =
    OnceLock::new();

pub(super) fn invalidate_rule_overrides_cache() {
    if let Ok(mut guard) = RULE_OVERRIDES_CACHE
        .get_or_init(|| RwLock::new(None))
        .write()
    {
        *guard = None;
    }
}

pub(super) fn parse_activation_overrides(
    rows: &[Vec<Option<String>>],
) -> Result<Map<String, Value>, &'static str> {
    if rows.len() > MAX_RULE_ACTIVATION_OVERRIDES + 1 {
        return Err("rule_activation_overrides_limit_exceeded");
    }

    fn normalize(mut value: Value) -> Result<Value, &'static str> {
        let fields = value
            .as_object_mut()
            .ok_or("invalid_rule_activation_override")?;
        if fields
            .get("mode")
            .and_then(Value::as_str)
            .is_some_and(|mode| mode.trim().eq_ignore_ascii_case("disabled"))
        {
            fields.insert("enabled".to_string(), Value::Bool(false));
        } else if fields.get("enabled").and_then(Value::as_bool).is_none() {
            return Err("invalid_rule_activation_override");
        }
        Ok(value)
    }

    let mut bulk = Map::new();
    let mut individual = Map::new();
    for row in rows {
        let [Some(key), Some(raw)] = row.as_slice() else {
            return Err("invalid_rule_activation_row");
        };
        let value: Value =
            serde_json::from_str(raw).map_err(|_| "invalid_rule_activation_json")?;
        if key == RULE_ACTIVATIONS_KEY {
            let Value::Object(mut entry) = value else {
                return Err("invalid_bulk_rule_activations");
            };
            let Some(Value::Object(entries)) = entry.remove("activations") else {
                return Err("invalid_bulk_rule_activations");
            };
            for (id, value) in entries {
                bulk.insert(id, normalize(value)?);
            }
        } else {
            let id = key
                .strip_prefix(RULE_ACTIVATION_KEY_PREFIX)
                .filter(|id| !id.is_empty())
                .ok_or("invalid_rule_activation_key")?;
            individual.insert(id.to_string(), normalize(value)?);
        }
    }
    if individual.len() > MAX_RULE_ACTIVATION_OVERRIDES {
        return Err("rule_activation_overrides_limit_exceeded");
    }
    bulk.extend(individual);
    Ok(bulk)
}

pub(super) async fn load_rule_overrides(
    db: &DbHandle,
) -> Result<Arc<Map<String, Value>>, &'static str> {
    if !db.is_configured() {
        return Ok(Arc::new(Map::new()));
    }
    let scope_key = db.cache_scope_key();
    let cache = RULE_OVERRIDES_CACHE.get_or_init(|| RwLock::new(None));
    if let Ok(guard) = cache.read() {
        if let Some((cached_scope, ts, map)) = guard.as_ref() {
            if *cached_scope == scope_key && ts.elapsed().as_secs() < RULE_OVERRIDES_CACHE_TTL_SECS
            {
                return Ok(Arc::clone(map));
            }
        }
    }
    let sql = format!(
        "SELECT key, value::text FROM state_kv WHERE key = {} OR key LIKE {} LIMIT {}",
        pg_quote_literal(RULE_ACTIVATIONS_KEY),
        pg_quote_literal(&format!("{RULE_ACTIVATION_KEY_PREFIX}%")),
        MAX_RULE_ACTIVATION_OVERRIDES + 2,
    );
    let result = db
        .query_single_readonly(&sql)
        .await
        .map_err(|_| "rule_activation_overrides_read_failed")?;
    let shared = Arc::new(parse_activation_overrides(&result.rows)?);
    if let Ok(mut w) = cache.write() {
        *w = Some((scope_key, Instant::now(), Arc::clone(&shared)));
    }
    Ok(shared)
}

#[derive(Clone, Debug, Default)]
pub(crate) struct RuleDisplayMeta {
    pub(crate) title_ko: String,
    pub(crate) title_en: String,
    pub(crate) resource_type: String,
    pub(crate) category: String,
}

pub(crate) async fn resolve_rule_display_meta_map(
    db: &DbHandle,
    rule_ids: &[String],
) -> HashMap<String, RuleDisplayMeta> {
    let mut out = HashMap::new();
    if rule_ids.is_empty() || !db.is_configured() {
        return out;
    }
    let Ok(snap) = load_rule_catalog_snapshot(db).await else {
        return out;
    };
    let wanted: HashSet<String> = rule_ids
        .iter()
        .map(|raw| {
            raw.trim()
                .strip_prefix("rule:")
                .unwrap_or(raw.trim())
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return out;
    }
    for entry in &snap.details {
        let key = entry
            .rule_id
            .trim()
            .strip_prefix("rule:")
            .unwrap_or(entry.rule_id.trim())
            .to_ascii_lowercase();
        if !wanted.contains(&key) || out.contains_key(&key) {
            continue;
        }
        let title_ko = if !entry.title_ko.trim().is_empty() {
            entry.title_ko.trim().to_string()
        } else {
            humanize_rule_title_ko(&entry.title_en, &entry.rule_id, &entry.resource_type_raw)
        };
        let title_en = if !entry.title_en.trim().is_empty() {
            entry.title_en.trim().to_string()
        } else {
            entry.rule_id.clone()
        };
        out.insert(
            key,
            RuleDisplayMeta {
                title_ko,
                title_en,
                resource_type: entry.resource_type_raw.clone(),
                category: entry.category_lower.clone(),
            },
        );
        if out.len() >= wanted.len() {
            break;
        }
    }
    out
}

pub async fn fetch_rule_severity(db: &DbHandle, rule_id: &str) -> Option<String> {
    let snap = load_rule_catalog_snapshot(db).await.ok()?;
    let active_key = format!("active:{rule_id}");
    let collected_key = format!("collected:{rule_id}");
    snap.severity_by_detail_key
        .get(&active_key)
        .or_else(|| snap.severity_by_detail_key.get(&collected_key))
        .filter(|s| !s.is_empty())
        .cloned()
}

pub async fn fetch_ontology_summary(db: &DbHandle) -> Value {
    let sql = "SELECT \
        (SELECT count(*) FROM ontology_object_type), \
        (SELECT count(*) FROM ontology_link_type), \
        (SELECT count(*) FROM ontology_resource), \
        (SELECT count(*) FROM ontology_link), \
        (SELECT count(*) FROM ontology_release)";
    match db.query_single_readonly(sql).await {
        Ok(q) => {
            let row = q.rows.first();
            json!({
                "measurement_status": "measured",
                "source": "postgres-direct",
                "object_type_count": row.and_then(|r| cell_i64(r, 0)),
                "link_type_count": row.and_then(|r| cell_i64(r, 1)),
                "instance_count": row.and_then(|r| cell_i64(r, 2)),
                "link_count": row.and_then(|r| cell_i64(r, 3)),
                "release_count": row.and_then(|r| cell_i64(r, 4))
            })
        }
        Err(_) => db.not_measured(
            "governance",
            "/api/v1/governance/summary",
            "postgres_unreachable",
        ),
    }
}

pub async fn fetch_ontology_graph(db: &DbHandle) -> Value {
    let summary = fetch_ontology_summary(db).await;
    if summary.get("measurement_status").and_then(Value::as_str) != Some("measured") {
        return db.not_measured(
            "governance",
            "/api/v1/governance/ontology/graph",
            "postgres_unreachable",
        );
    }

    let kv_sql = "SELECT \
        COALESCE((value->>'object_type_count')::bigint, 0), \
        COALESCE((value->>'link_type_count')::bigint, 0), \
        COALESCE((value->>'action_type_count')::bigint, 0), \
        COALESCE((value->>'interface_type_count')::bigint, 0), \
        COALESCE((value->>'function_type_count')::bigint, 0), \
        COALESCE(value->>'ontology_release_digest', ''), \
        COALESCE(jsonb_array_length(value->'nodes'), 0), \
        COALESCE(jsonb_array_length(value->'edges'), 0) \
        FROM state_kv WHERE key = 'operator-projection:operations:ontology.graph' LIMIT 1";
    let ot_sql = "SELECT name, version, key_field, COALESCE(description, '') \
                  FROM ontology_object_type ORDER BY name ASC LIMIT 500";
    let lt_sql = "SELECT name, from_type, to_type, cardinality, is_causal, is_transitive, COALESCE(description, '') \
                  FROM ontology_link_type ORDER BY name ASC LIMIT 500";
    let ot_inst_sql =
        "SELECT object_type, count(*) FROM ontology_resource GROUP BY 1 ORDER BY 2 DESC LIMIT 500";
    let lt_inst_sql =
        "SELECT link_type, count(*) FROM ontology_link GROUP BY 1 ORDER BY 2 DESC LIMIT 500";
    let rel_sql = "SELECT digest FROM ontology_release ORDER BY created_at DESC LIMIT 1";

    let (kv_res, ot_res, lt_res, ot_inst_res, lt_inst_res, rel_res) = tokio::join!(
        db.query_single_readonly(kv_sql),
        db.query_single_readonly(ot_sql),
        db.query_single_readonly(lt_sql),
        db.query_single_readonly(ot_inst_sql),
        db.query_single_readonly(lt_inst_sql),
        db.query_single_readonly(rel_sql),
    );
    let latest_rel_digest = rel_res
        .ok()
        .and_then(|r| r.rows.first().map(|row| cell_str(row, 0)))
        .filter(|s| !s.is_empty());

    let (
        kv_ot,
        kv_lt,
        action_types,
        interface_types,
        function_types,
        release_digest,
        _graph_node_count,
        _graph_edge_count,
    ) = kv_res
        .ok()
        .and_then(|r| r.rows.first().cloned())
        .map(|row| {
            (
                cell_i64(&row, 0),
                cell_i64(&row, 1),
                cell_i64(&row, 2),
                cell_i64(&row, 3),
                cell_i64(&row, 4),
                cell_str(&row, 5),
                cell_i64(&row, 6),
                cell_i64(&row, 7),
            )
        })
        .unwrap_or((None, None, None, None, None, String::new(), None, None));

    let mut ot_counts: HashMap<String, i64> = HashMap::new();
    if let Ok(r) = ot_inst_res {
        for row in &r.rows {
            ot_counts.insert(cell_str(row, 0), cell_i64(row, 1).unwrap_or(0));
        }
    }
    let mut lt_counts: HashMap<String, i64> = HashMap::new();
    if let Ok(r) = lt_inst_res {
        for row in &r.rows {
            lt_counts.insert(cell_str(row, 0), cell_i64(row, 1).unwrap_or(0));
        }
    }

    let mut object_types: Vec<Value> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();
    if let Ok(r) = ot_res {
        for row in &r.rows {
            let name = cell_str(row, 0);
            let version = cell_str(row, 1);
            let key_field = cell_str(row, 2);
            let desc = cell_str(row, 3);
            let inst_cnt = *ot_counts.get(&name).unwrap_or(&0);
            let label_ko = ontology_type_label_ko(&name);
            let community = ontology_type_community(&name);
            object_types.push(json!({
                "name": name,
                "label_ko": label_ko,
                "version": version,
                "key_field": key_field,
                "instance_count": inst_cnt,
                "description": desc,
            }));
            nodes.push(json!({
                "id": name,
                "label": name,
                "label_ko": label_ko,
                "kind": "ObjectType",
                "community": community,
                "version": version,
                "instance_count": inst_cnt,
                "description": desc
            }));
        }
    }

    let mut link_types: Vec<Value> = Vec::new();
    let mut edges: Vec<Value> = Vec::new();
    if let Ok(r) = lt_res {
        for (idx, row) in r.rows.iter().enumerate() {
            let name = cell_str(row, 0);
            let from_type = cell_str(row, 1);
            let to_type = cell_str(row, 2);
            let cardinality = cell_str(row, 3);
            let is_causal = cell_str(row, 4) == "t" || cell_str(row, 4) == "true";
            let is_transitive = cell_str(row, 5) == "t" || cell_str(row, 5) == "true";
            let desc = cell_str(row, 6);
            let edge_cnt = *lt_counts.get(&name).unwrap_or(&0);
            link_types.push(json!({
                "name": name,
                "from_type": from_type,
                "to_type": to_type,
                "cardinality": cardinality,
                "is_causal": is_causal,
                "is_transitive": is_transitive,
                "instance_edge_count": edge_cnt,
                "description": desc,
            }));
            edges.push(json!({
                "id": format!("{from_type}:{name}:{to_type}:{idx}"),
                "source": from_type,
                "target": to_type,
                "link_type": name,
                "cardinality": cardinality,
                "is_causal": is_causal,
                "is_transitive": is_transitive,
                "instance_edge_count": edge_cnt,
                "description": desc
            }));
        }
    }

    let resolved_release_digest = latest_rel_digest.unwrap_or(release_digest);
    let total_ot = summary
        .get("object_type_count")
        .and_then(Value::as_i64)
        .unwrap_or(nodes.len() as i64);
    let total_lt = summary
        .get("link_type_count")
        .and_then(Value::as_i64)
        .unwrap_or(edges.len() as i64);
    let truncated = (nodes.len() as i64) < total_ot || (edges.len() as i64) < total_lt;

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "mutation_authority": false,
        "meaning_validation_only": true,
        "object_type_count": summary.get("object_type_count").cloned().or_else(|| kv_ot.map(Value::from)),
        "link_type_count": summary.get("link_type_count").cloned().or_else(|| kv_lt.map(Value::from)),
        "instance_count": summary.get("instance_count").cloned(),
        "link_count": summary.get("link_count").cloned(),
        "release_count": summary.get("release_count").cloned(),
        "action_type_count": action_types,
        "interface_type_count": interface_types,
        "function_type_count": function_types,
        "node_count": nodes.len(),
        "edge_count": edges.len(),
        "truncated": truncated,
        "ontology_release_digest": resolved_release_digest,
        "nodes": nodes,
        "edges": edges,
        "object_types": object_types,
        "link_types": link_types
    })
}
