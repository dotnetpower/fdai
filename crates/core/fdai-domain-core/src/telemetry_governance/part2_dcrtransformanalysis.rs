// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_dcrtransformanalysis` split from `telemetry_governance`.

#[allow(unused_imports)]
use super::*;


#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DcrTransformAnalysis {
    pub has_transform_kql: bool,
    pub may_filter_logs: bool,
    pub custom_output_tables: Vec<String>,
}

/// Analyze Azure Data Collection Rule (`Microsoft.Insights/dataCollectionRules`) properties to
/// detect `transformKql` filtering/drops and custom `*_CL` destination tables.
#[must_use]
pub fn analyze_dcr_transform_kql(dcr_props: &Value) -> DcrTransformAnalysis {
    let mut out = DcrTransformAnalysis::default();
    let mut seen_tables = BTreeSet::new();
    let Some(flows) = dcr_props.get("dataFlows").and_then(Value::as_array) else {
        return out;
    };
    for flow in flows {
        if let Some(tkql) = flow.get("transformKql").and_then(Value::as_str) {
            let clean = tkql.trim();
            if !clean.is_empty() && !clean.eq_ignore_ascii_case("source") {
                out.has_transform_kql = true;
                let low = clean.to_ascii_lowercase();
                if low.contains("where ")
                    || low.contains("project-away")
                    || low.contains("summarize")
                    || low.contains("sample")
                {
                    out.may_filter_logs = true;
                }
            }
        }
        if let Some(os) = flow.get("outputStream").and_then(Value::as_str) {
            if let Some(custom_tbl) = os.strip_prefix("Custom-") {
                let t = custom_tbl.trim();
                if is_valid_kql_identifier(t) && seen_tables.insert(t.to_ascii_lowercase()) {
                    out.custom_output_tables.push(t.to_string());
                }
            }
        }
        if let Some(streams) = flow.get("streams").and_then(Value::as_array) {
            for s in streams.iter().filter_map(Value::as_str) {
                if let Some(custom_tbl) = s.strip_prefix("Custom-") {
                    let t = custom_tbl.trim();
                    if is_valid_kql_identifier(t) && seen_tables.insert(t.to_ascii_lowercase()) {
                        out.custom_output_tables.push(t.to_string());
                    }
                }
            }
        }
    }
    out
}

/// Parse ARM `.../providers/Microsoft.Insights/diagnosticSettings` payload into 1:N bindings keyed
/// by `(resource_id, setting_name, category, destination_type, destination_id)`.
#[must_use]
pub fn parse_arm_diagnostic_settings(
    resource_arm_id: &str,
    payload: &Value,
) -> Vec<DiagnosticSettingBinding> {
    let mut out = Vec::new();
    let Some(items) = payload.get("value").and_then(Value::as_array) else {
        return out;
    };
    for item in items.iter().take(5) {
        let setting_name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .trim();
        let Some(props) = item.get("properties").and_then(Value::as_object) else {
            continue;
        };
        let dedicated = props
            .get("logAnalyticsDestinationType")
            .and_then(Value::as_str)
            .is_some_and(|v| v.eq_ignore_ascii_case("Dedicated"));

        let mut destinations: Vec<(&'static str, String)> = Vec::new();
        if let Some(ws) = props
            .get("workspaceId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            destinations.push(("log_analytics_workspace", ws.to_string()));
        }
        if let Some(sa) = props
            .get("storageAccountId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            destinations.push(("storage_account", sa.to_string()));
        }
        if let Some(eh) = props
            .get("eventHubAuthorizationRuleId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            destinations.push(("event_hub", eh.to_string()));
        }
        if destinations.is_empty() {
            continue;
        }

        let mut categories = Vec::new();
        if let Some(logs) = props.get("logs").and_then(Value::as_array) {
            for log_entry in logs {
                if !log_entry
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    continue;
                }
                if let Some(cat) = log_entry
                    .get("category")
                    .or_else(|| log_entry.get("categoryGroup"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    categories.push(cat.to_string());
                }
            }
        }
        if categories.is_empty() {
            categories.push(String::from("allLogs"));
        }

        for cat in &categories {
            for (dtype, did) in &destinations {
                out.push(DiagnosticSettingBinding {
                    resource_id: resource_arm_id.trim().to_string(),
                    setting_name: setting_name.to_string(),
                    category: cat.clone(),
                    destination_type: (*dtype).to_string(),
                    destination_id: did.clone(),
                    dedicated_table_mode: dedicated && *dtype == "log_analytics_workspace",
                });
            }
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceTablePlanInfo {
    pub table_name: String,
    pub plan_tier: TelemetryPlanTier,
    pub retention_days: Option<i32>,
    pub total_retention_days: Option<i32>,
}

/// Parse ARM `.../workspaces/{name}/tables` response into accurate plan & retention records
/// (`Analytics` / `Basic` / `Auxiliary` / `Archive`) instead of hardcoding `Analytics`.
#[must_use]
pub fn parse_arm_workspace_tables(payload: &Value) -> Vec<WorkspaceTablePlanInfo> {
    let mut out = Vec::new();
    let Some(items) = payload.get("value").and_then(Value::as_array) else {
        return out;
    };
    for item in items {
        let Some(name) = item
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| is_valid_kql_identifier(s))
        else {
            continue;
        };
        let props = item.get("properties").unwrap_or(&Value::Null);
        let plan_raw = props
            .get("plan")
            .and_then(Value::as_str)
            .unwrap_or("Analytics");
        let retention = props
            .get("retentionInDays")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok());
        let total_retention = props
            .get("totalRetentionInDays")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok());
        out.push(WorkspaceTablePlanInfo {
            table_name: name.to_string(),
            plan_tier: TelemetryPlanTier::parse_tier(plan_raw),
            retention_days: retention,
            total_retention_days: total_retention,
        });
    }
    out
}

/// Check whether a lookback window falls beyond interactive retention into Archive tier
/// (which requires an Approver/Owner HIL Search Job rather than a synchronous KQL query).
#[must_use]
pub fn requires_archive_search_job(
    lookback_minutes: u32,
    retention_days: Option<i32>,
    plan_tier: TelemetryPlanTier,
) -> bool {
    if plan_tier == TelemetryPlanTier::Archive {
        return true;
    }
    if let Some(ret_days) = retention_days.filter(|d| *d > 0) {
        let interactive_mins = (ret_days as u32).saturating_mul(24 * 60);
        return lookback_minutes > interactive_mins;
    }
    false
}

/// Deterministic TraceQL guard for explicitly enrolled Tempo / Jaeger backends.
pub fn validate_traceql_query(
    traceql: &str,
    is_source_classified: bool,
    limit: u32,
) -> Result<(), &'static str> {
    if !is_source_classified {
        return Err("unclassified_tempo_stream_denied_l3");
    }
    let trimmed = traceql.trim();
    if trimmed.is_empty() || trimmed.len() > 2_000 {
        return Err("traceql_length_out_of_bounds");
    }
    if limit == 0 || limit > DEFAULT_MAX_ROWS_CAP {
        return Err("traceql_limit_out_of_bounds");
    }
    if trimmed.contains('`') || trimmed.contains(';') {
        return Err("traceql_forbidden_character");
    }
    let compact: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if compact == "{}"
        || compact.contains("{true}")
        || has_unbounded_regex_matcher(&compact)
    {
        return Err("traceql_unbounded_trace_scan_forbidden");
    }
    if !compact.contains('{') || !compact.contains('}') {
        return Err("traceql_selector_required");
    }
    Ok(())
}

/// Strictly validate a Classic Application Insights App ID (GUID or ASCII slug, no path/query chars).
#[must_use]
pub fn is_valid_app_insights_app_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    (8..=64).contains(&trimmed.len())
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Schema-grounded validator for `QueryMode::GuardedAdhoc` (Wave 3):
/// enforces root table match, mandatory `TimeGenerated` lookback, `validate_kql_query`,
/// complete clause structure (forbidding `extend`, `union`, `join`, `project-reorder`,
/// multiple `project`, PII columns in `where`), positive L1 column allowlist against cached
/// `/metadata` schema, and L2 numeric `bin(TimeGenerated, >=5m)` + approved dimensions.
pub fn validate_guarded_adhoc_kql(
    kql: &str,
    privacy: PrivacyAccessLevel,
    plan_tier: TelemetryPlanTier,
    allowed_table: &str,
    schema_columns: &[String],
    approved_l1_columns: &[String],
) -> Result<(), &'static str> {
    validate_kql_query(kql, privacy, plan_tier)?;
    let norm = normalize_kql_whitespace(kql.trim());

    // First token must strictly match the governed target table (cannot pivot to SigninLogs).
    let first_tok = norm.split_whitespace().next().unwrap_or("");
    if !first_tok.eq_ignore_ascii_case(allowed_table.trim()) {
        return Err("adhoc_kql_root_table_mismatch");
    }
    if !norm.contains("timegenerated") || !norm.contains("ago(") {
        return Err("adhoc_kql_missing_timegenerated_lookback");
    }

    // For L1/L2, block operators that can reintroduce denied tables or alias excluded PII columns.
    if matches!(
        privacy,
        PrivacyAccessLevel::L1PositiveProjection | PrivacyAccessLevel::L2AggregateOnly
    ) {
        let structural_forbidden = [
            " | extend ",
            " | union ",
            "union ",
            " | join ",
            " | project-reorder",
            " | project-away",
            " | project-rename",
            " | project-keep",
            " | mv-expand",
            " | parse ",
            " | serialize",
        ];
        if structural_forbidden.iter().any(|tok| norm.contains(tok)) {
            return Err("adhoc_kql_privacy_bypass_operator_forbidden");
        }
        // Prevent boolean inference oracle via `| where <pii_column> ...`
        let policy = load_embedded_telemetry_privacy_policy();
        for clause in norm.split(" | ").skip(1) {
            if clause.starts_with("where ") {
                for needle in policy
                    .pii_column_heuristics
                    .iter()
                    .map(String::as_str)
                    .chain(DEFAULT_PII_COLUMN_HEURISTICS.iter().copied())
                {
                    if clause.contains(needle) {
                        return Err("adhoc_kql_pii_predicate_inference_forbidden");
                    }
                }
            }
        }
    }

    // For L1: require exactly ONE `| project ` clause and check every column against positive allowlist
    // AND cached schema (when schema is present). Forbid aliases (`=`) that copy hidden PII columns.
    if privacy == PrivacyAccessLevel::L1PositiveProjection {
        if approved_l1_columns.is_empty() {
            return Err("l1_positive_allowlist_empty");
        }
        if norm.matches(" | project ").count() != 1 {
            return Err("adhoc_l1_requires_single_positive_project");
        }
        let Some(after_proj) = norm.split(" | project ").nth(1) else {
            return Err("l1_requires_positive_project_clause");
        };
        let proj_clause = after_proj.split(" | ").next().unwrap_or("").trim();
        if proj_clause.is_empty() || proj_clause.contains('=') || proj_clause.contains('(') {
            return Err("adhoc_l1_computed_projection_forbidden");
        }
        for col in proj_clause.split(',').map(str::trim) {
            if !is_valid_kql_identifier(col) {
                return Err("l1_invalid_column_identifier");
            }
            let in_approved = approved_l1_columns
                .iter()
                .any(|a| a.eq_ignore_ascii_case(col));
            if !in_approved {
                return Err("l1_column_not_in_positive_allowlist");
            }
            if !schema_columns.is_empty()
                && !schema_columns.iter().any(|s| s.eq_ignore_ascii_case(col))
            {
                return Err("adhoc_kql_column_not_in_workspace_schema");
            }
        }
    }

    // For L2: require exactly one `| summarize `, numeric `bin(TimeGenerated, >=5m)`, and approved dims only.
    if privacy == PrivacyAccessLevel::L2AggregateOnly {
        if norm.matches(" | summarize ").count() != 1 {
            return Err("l2_requires_summarize_aggregation");
        }
        let Some(after_sum) = norm.split(" | summarize ").nth(1) else {
            return Err("l2_requires_summarize_aggregation");
        };
        let sum_clause = after_sum.split(" | ").next().unwrap_or("");
        let Some(by_part) = sum_clause.split(" by ").nth(1) else {
            return Err("l2_requires_approved_group_by");
        };
        let bin_mins = parse_kql_time_bin_minutes(by_part).ok_or("l2_requires_coarse_time_bin")?;
        if bin_mins < DEFAULT_MIN_L2_BIN_MINUTES {
            return Err("l2_time_bin_too_fine");
        }
        let policy = load_embedded_telemetry_privacy_policy();
        let mut dim_count = 0usize;
        for dim_raw in by_part.split(',') {
            let d = dim_raw.trim();
            if d.starts_with("bin(") || d.ends_with("m)") || d.ends_with("h)") || d.ends_with("d)") {
                continue;
            }
            if !is_valid_kql_identifier(d) {
                return Err("l2_invalid_dimension_identifier");
            }
            let allowed = policy.l2_approved_dimensions.contains(&d.to_ascii_lowercase())
                || DEFAULT_L2_APPROVED_DIMENSIONS
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(d));
            if !allowed {
                return Err("l2_dimension_not_in_allowlist");
            }
            dim_count += 1;
        }
        if dim_count == 0 || dim_count > 4 {
            return Err("l2_dimensions_required_bounded");
        }
    }

    Ok(())
}

pub(super) fn parse_kql_time_bin_minutes(by_clause_lower: &str) -> Option<u32> {
    let idx = by_clause_lower.find("bin(")?;
    let inner = by_clause_lower[idx + 4..].split(')').next()?;
    let (col_part, dur_part) = inner.split_once(',')?;
    if col_part.trim() != "timegenerated" {
        return None;
    }
    let dur = dur_part.trim();
    if let Some(num) = dur.strip_suffix('m') {
        num.trim().parse::<u32>().ok()
    } else if let Some(num) = dur.strip_suffix('h') {
        num.trim().parse::<u32>().ok().map(|h| h.saturating_mul(60))
    } else if let Some(num) = dur.strip_suffix('d') {
        num.trim().parse::<u32>().ok().map(|d| d.saturating_mul(1440))
    } else {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryRecipeCandidateDraft {
    pub candidate_id: String,
    pub workspace_id: String,
    pub table_name: String,
    pub autonomy_mode: String,
    pub requires_hil_approval: bool,
    pub privacy_level: PrivacyAccessLevel,
    pub approved_columns: Vec<String>,
    pub backtest_samples: u32,
}

/// Governed Shadow -> Promotion transition check (Event-Bus + Authoritative Promotion Registry).
/// Never allows autonomous promotion from discovered logs without Approver/Owner HIL + backtest.
pub fn validate_recipe_promotion_transition(
    candidate: &TelemetryRecipeCandidateDraft,
    approver_role: &str,
    promotion_event_id: &str,
) -> Result<(), &'static str> {
    if !candidate.autonomy_mode.eq_ignore_ascii_case("shadow") {
        return Err("promotion_requires_shadow_origin");
    }
    if !candidate.requires_hil_approval {
        return Err("promotion_hil_flag_must_be_true");
    }
    let role = approver_role.trim().to_ascii_lowercase();
    if !matches!(role.as_str(), "approver" | "owner") {
        return Err("promotion_requires_approver_or_owner_role");
    }
    if promotion_event_id.trim().len() < 8 {
        return Err("promotion_requires_event_bus_id");
    }
    if candidate.backtest_samples < 5 {
        return Err("promotion_insufficient_backtest_samples");
    }
    if matches!(
        candidate.privacy_level,
        PrivacyAccessLevel::L3DenyGovernancePii | PrivacyAccessLevel::L4HilBreakGlassOnly
    ) {
        return Err("promotion_forbidden_for_l3_or_l4_table");
    }
    if candidate.privacy_level == PrivacyAccessLevel::L1PositiveProjection
        && candidate.approved_columns.is_empty()
    {
        return Err("promotion_l1_requires_positive_column_allowlist");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelemetryPreflightStatus {
    WorkspaceFull,
    ResourceCentricOnly,
    TableRbacPartial,
    AmplsPrivateOnlyBlocked,
    PublicQueryDisabled,
    SuppressedByOperatorDenial,
    OutOfRgBoundary,
    DiagnosticWarmingUp,
    Forbidden403,
}

impl TelemetryPreflightStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WorkspaceFull => "workspace_full",
            Self::ResourceCentricOnly => "resource_centric_only",
            Self::TableRbacPartial => "table_rbac_partial",
            Self::AmplsPrivateOnlyBlocked => "ampls_private_only_blocked",
            Self::PublicQueryDisabled => "public_query_disabled",
            Self::SuppressedByOperatorDenial => "suppressed_by_operator_denial",
            Self::OutOfRgBoundary => "out_of_rg_boundary",
            Self::DiagnosticWarmingUp => "diagnostic_warming_up",
            Self::Forbidden403 => "forbidden_403",
        }
    }
}
