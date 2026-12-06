//! SRP submodule `part1_telemetryprivacypolicy` split from `telemetry_governance`.

#[allow(unused_imports)]
use super::*;


pub(super) const EMBEDDED_PRIVACY_POLICY_YAML: &str =
    include_str!("../../../../../config/telemetry-privacy-policy.yaml");

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TelemetryPrivacyPolicy {
    pub policy_id: String,
    pub policy_revision: String,
    pub denied_tables: BTreeSet<String>,
    pub pii_column_heuristics: Vec<String>,
    pub l2_approved_dimensions: BTreeSet<String>,
    pub l1_approved_table_columns: BTreeMap<String, Vec<String>>,
}

pub(super) static CACHED_EMBEDDED_POLICY: OnceLock<TelemetryPrivacyPolicy> = OnceLock::new();

/// Load and parse `config/telemetry-privacy-policy.yaml` as the single source of truth at runtime.
#[must_use]
pub fn load_embedded_telemetry_privacy_policy() -> &'static TelemetryPrivacyPolicy {
    CACHED_EMBEDDED_POLICY.get_or_init(|| parse_telemetry_privacy_policy_yaml(EMBEDDED_PRIVACY_POLICY_YAML))
}

#[must_use]
pub fn parse_telemetry_privacy_policy_yaml(raw: &str) -> TelemetryPrivacyPolicy {
    let mut pol = TelemetryPrivacyPolicy::default();
    let mut section = "";
    let mut subsection = "";
    let mut current_table: Option<String> = None;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            subsection = "";
            current_table = None;
            if let Some((k, v)) = trimmed.split_once(':') {
                let key = k.trim();
                let val = v.trim().trim_matches('"').trim_matches('\'');
                match key {
                    "policy_id" => pol.policy_id = val.to_string(),
                    "policy_revision" => pol.policy_revision = val.to_string(),
                    "l1_positive_projection" => section = "l1",
                    "l2_aggregate_only" => section = "l2",
                    "l3_deny_governance_pii" => section = "l3",
                    _ => section = "",
                }
            }
            continue;
        }
        if indent == 2 {
            current_table = None;
            if let Some((k, _)) = trimmed.split_once(':') {
                subsection = match (section, k.trim()) {
                    ("l1", "approved_table_columns") => "l1_tables",
                    ("l2", "approved_dimensions") => "l2_dims",
                    ("l3", "denied_tables") => "l3_tables",
                    ("l3", "pii_column_heuristics") => "l3_heuristics",
                    _ => "",
                };
            }
            continue;
        }
        if indent == 4 && subsection == "l1_tables" {
            if let Some((tbl, _)) = trimmed.split_once(':') {
                let t = tbl.trim().to_ascii_lowercase();
                if !t.is_empty() {
                    current_table = Some(t.clone());
                    pol.l1_approved_table_columns.entry(t).or_default();
                }
            }
            continue;
        }
        if let Some(item) = trimmed.strip_prefix("- ") {
            let val = item.trim().trim_matches('"').trim_matches('\'');
            if val.is_empty() {
                continue;
            }
            match subsection {
                "l1_tables" => {
                    if let Some(ref tbl) = current_table {
                        if let Some(cols) = pol.l1_approved_table_columns.get_mut(tbl) {
                            cols.push(val.to_string());
                        }
                    }
                }
                "l2_dims" => {
                    pol.l2_approved_dimensions.insert(val.to_ascii_lowercase());
                }
                "l3_tables" => {
                    pol.denied_tables.insert(val.to_ascii_lowercase());
                }
                "l3_heuristics" => {
                    pol.pii_column_heuristics.push(val.to_ascii_lowercase());
                }
                _ => {}
            }
        }
    }
    pol
}

pub const DEFAULT_MIN_COHORT_SIZE: u64 = 5;
pub const DEFAULT_MIN_L2_BIN_MINUTES: u32 = 5;
pub const DEFAULT_MAX_L2_QUERIES_PER_INVESTIGATION: u32 = 4;
pub const DEFAULT_MAX_ROWS_CAP: u32 = 500;
pub const DEFAULT_DIAGNOSTIC_WARMING_SECS: i64 = 90 * 60;
pub const DEFAULT_MAX_PROMQL_DATA_POINTS: u64 = 1_440;
pub const DEFAULT_L4_MAX_TTL_SECS: i64 = 900;

pub const OFFICIAL_AZURE_TELEMETRY_HOSTS: &[&str] = &[
    "https://api.loganalytics.io",
    "https://api.applicationinsights.io",
    "https://management.azure.com",
];

pub const DEFAULT_DENIED_PII_TABLES: &[&str] = &[
    "signinlogs",
    "noninteractiveusersigninlogs",
    "auditlogs",
    "aaduserriskevents",
];

pub const DEFAULT_PII_COLUMN_HEURISTICS: &[&str] = &[
    "email",
    "phone",
    "mobile",
    "ssn",
    "rrn",
    "jumin",
    "resident",
    "passport",
    "cardnumber",
    "creditcard",
    "accountnumber",
    "address",
    "birthdate",
    "patient",
    "userprincipalname",
    "callerip",
    "clientip",
    "requestbody",
    "querystring",
    "authorization",
    "cookie",
];

pub const DEFAULT_L2_APPROVED_DIMENSIONS: &[&str] = &[
    "type",
    "category",
    "level",
    "severitylevel",
    "resultcode",
    "resulttype",
    "success",
    "activitystatusvalue",
    "approlename",
    "podnamespace",
    "objectkind",
    "reason",
    "resourceprovider",
    "httpstatusclass",
    "region",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueryMode {
    ReviewedRecipe,
    SchemaAst,
    GuardedAdhoc,
}

impl QueryMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReviewedRecipe => "reviewed_recipe",
            Self::SchemaAst => "schema_ast",
            Self::GuardedAdhoc => "guarded_adhoc",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrivacyAccessLevel {
    L0AllowFull,
    L1PositiveProjection,
    L2AggregateOnly,
    L3DenyGovernancePii,
    L4HilBreakGlassOnly,
}

impl PrivacyAccessLevel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::L0AllowFull => "L0",
            Self::L1PositiveProjection => "L1",
            Self::L2AggregateOnly => "L2",
            Self::L3DenyGovernancePii => "L3",
            Self::L4HilBreakGlassOnly => "L4",
        }
    }

    #[must_use]
    pub fn parse_level(raw: &str) -> Self {
        match raw.trim().to_ascii_uppercase().as_str() {
            "L0" | "ALLOW_FULL" => Self::L0AllowFull,
            "L1" | "POSITIVE_PROJECTION" => Self::L1PositiveProjection,
            "L2" | "AGGREGATE_ONLY" => Self::L2AggregateOnly,
            "L4" | "HIL_BREAKGLASS_ONLY" => Self::L4HilBreakGlassOnly,
            // Fail-closed default for any unknown classification string.
            _ => Self::L3DenyGovernancePii,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelemetryPlanTier {
    Analytics,
    Basic,
    Auxiliary,
    Archive,
}

impl TelemetryPlanTier {
    #[must_use]
    pub fn parse_tier(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "basic" => Self::Basic,
            "auxiliary" | "lake" => Self::Auxiliary,
            "archive" => Self::Archive,
            _ => Self::Analytics,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Analytics => "Analytics",
            Self::Basic => "Basic",
            Self::Auxiliary => "Auxiliary",
            Self::Archive => "Archive",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelemetryBackendKind {
    AzureLogAnalytics,
    AzureResourceCentricLogs,
    AzureAppInsightsClassic,
    AzureMonitorMetrics,
    Prometheus,
    GrafanaLoki,
    ManagedGrafanaProxy,
    Tempo,
}

impl TelemetryBackendKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AzureLogAnalytics => "azure_log_analytics",
            Self::AzureResourceCentricLogs => "azure_resource_centric_logs",
            Self::AzureAppInsightsClassic => "azure_app_insights_classic",
            Self::AzureMonitorMetrics => "azure_monitor_metrics",
            Self::Prometheus => "prometheus",
            Self::GrafanaLoki => "grafana_loki",
            Self::ManagedGrafanaProxy => "managed_grafana_proxy",
            Self::Tempo => "tempo",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthorizedScopeEnvelope {
    pub tenant_id: String,
    pub approved_subscriptions: BTreeSet<String>,
    /// Empty means subscription-wide scope for approved subscriptions; non-empty restricts to exact RGs.
    pub authorized_resource_groups: BTreeSet<String>,
    /// Explicitly enrolled and pinned HTTPS origins for OSS backends (never auto-populated from discovery).
    pub enrolled_oss_origins: BTreeSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeMembership {
    InsideEnvelope,
    ExternalStubOutOfRgBoundary,
    OutsideApprovedSubscription,
}

impl AuthorizedScopeEnvelope {
    #[must_use]
    pub fn check_arm_scope(&self, arm_id: &str) -> ScopeMembership {
        if self.approved_subscriptions.is_empty() {
            return ScopeMembership::OutsideApprovedSubscription;
        }
        let lower = arm_id.trim().to_ascii_lowercase();
        let Some(sub) = extract_arm_segment(&lower, "subscriptions") else {
            return ScopeMembership::OutsideApprovedSubscription;
        };
        if !self
            .approved_subscriptions
            .iter()
            .any(|s| s.eq_ignore_ascii_case(sub))
        {
            return ScopeMembership::OutsideApprovedSubscription;
        }
        if self.authorized_resource_groups.is_empty() {
            return ScopeMembership::InsideEnvelope;
        }
        let Some(rg) = extract_arm_segment(&lower, "resourcegroups") else {
            return ScopeMembership::ExternalStubOutOfRgBoundary;
        };
        let rg_key = format!("{sub}/{rg}");
        if self
            .authorized_resource_groups
            .iter()
            .any(|g| g.eq_ignore_ascii_case(rg) || g.eq_ignore_ascii_case(&rg_key))
        {
            ScopeMembership::InsideEnvelope
        } else {
            ScopeMembership::ExternalStubOutOfRgBoundary
        }
    }

    /// Discovery != Authority: reject any URL outside fixed official Azure hosts or explicitly
    /// enrolled OSS origins. Never transmit bearer tokens to discovered arbitrary URLs.
    pub fn validate_endpoint_authority(
        &self,
        endpoint_url: &str,
        backend: TelemetryBackendKind,
    ) -> Result<String, &'static str> {
        let trimmed = endpoint_url.trim();
        if !trimmed.starts_with("https://") {
            return Err("endpoint_rejected_https_required");
        }
        let Some(origin) = extract_https_origin(trimmed) else {
            return Err("endpoint_rejected_malformed_origin");
        };
        if is_private_or_metadata_origin(&origin) {
            return Err("endpoint_rejected_private_or_metadata_host");
        }
        match backend {
            TelemetryBackendKind::AzureLogAnalytics
            | TelemetryBackendKind::AzureResourceCentricLogs => {
                if origin.eq_ignore_ascii_case("https://api.loganalytics.io") {
                    Ok(origin)
                } else {
                    Err("endpoint_rejected_not_official_log_analytics_host")
                }
            }
            TelemetryBackendKind::AzureAppInsightsClassic => {
                if origin.eq_ignore_ascii_case("https://api.applicationinsights.io") {
                    Ok(origin)
                } else {
                    Err("endpoint_rejected_not_official_app_insights_host")
                }
            }
            TelemetryBackendKind::AzureMonitorMetrics => {
                if origin.eq_ignore_ascii_case("https://management.azure.com") {
                    Ok(origin)
                } else {
                    Err("endpoint_rejected_not_official_arm_host")
                }
            }
            TelemetryBackendKind::Prometheus
            | TelemetryBackendKind::GrafanaLoki
            | TelemetryBackendKind::ManagedGrafanaProxy
            | TelemetryBackendKind::Tempo => {
                if self
                    .enrolled_oss_origins
                    .iter()
                    .any(|pinned| pinned.eq_ignore_ascii_case(&origin))
                {
                    Ok(origin)
                } else {
                    Err("endpoint_rejected_oss_origin_not_enrolled_and_pinned")
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticSettingBinding {
    pub resource_id: String,
    pub setting_name: String,
    pub category: String,
    pub destination_type: String,
    pub destination_id: String,
    pub dedicated_table_mode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossRgQueryRoute {
    WorkspaceDirect,
    ResourceCentricFallback,
    CrossRgWorkspacePermissionRequired,
    ResourceOutsideAuthorizedRgBoundary,
    OutsideApprovedSubscription,
}

#[must_use]
pub fn resolve_cross_rg_query_route(
    resource_arm_id: &str,
    workspace_arm_id: &str,
    envelope: &AuthorizedScopeEnvelope,
    workspace_requires_workspace_permissions: bool,
) -> CrossRgQueryRoute {
    if envelope.check_arm_scope(resource_arm_id) != ScopeMembership::InsideEnvelope {
        return match envelope.check_arm_scope(resource_arm_id) {
            ScopeMembership::ExternalStubOutOfRgBoundary => {
                CrossRgQueryRoute::ResourceOutsideAuthorizedRgBoundary
            }
            _ => CrossRgQueryRoute::OutsideApprovedSubscription,
        };
    }
    match envelope.check_arm_scope(workspace_arm_id) {
        ScopeMembership::InsideEnvelope => CrossRgQueryRoute::WorkspaceDirect,
        ScopeMembership::ExternalStubOutOfRgBoundary
        | ScopeMembership::OutsideApprovedSubscription => {
            if workspace_requires_workspace_permissions {
                CrossRgQueryRoute::CrossRgWorkspacePermissionRequired
            } else {
                CrossRgQueryRoute::ResourceCentricFallback
            }
        }
    }
}

/// Strictly validate a canonical Azure ARM resource ID (`/subscriptions/{sub}/resourceGroups/{rg}/providers/...`).
/// Rejects percent-encoding (`%`), backslashes (`\`), path traversal (`..`), query/fragment (`?`, `#`, `@`),
/// quotes, whitespace, and control characters so URL path traversal and KQL string escapes are impossible.
#[must_use]
pub fn is_valid_canonical_arm_resource_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.len() < 32 || trimmed.len() > 1024 || !trimmed.starts_with('/') {
        return false;
    }
    if trimmed.contains("..")
        || trimmed.contains('%')
        || trimmed.contains('\\')
        || trimmed.contains('?')
        || trimmed.contains('#')
        || trimmed.contains('@')
        || trimmed.contains('\'')
        || trimmed.contains('"')
        || trimmed.contains(';')
    {
        return false;
    }
    if !trimmed.bytes().all(|b| {
        b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.')
    }) {
        return false;
    }
    let segs: Vec<&str> = trimmed.split('/').skip(1).collect();
    if segs.len() < 8 || segs.iter().any(|s| s.is_empty() || *s == "." || *s == "..") {
        return false;
    }
    segs[0].eq_ignore_ascii_case("subscriptions")
        && segs[2].eq_ignore_ascii_case("resourcegroups")
        && segs[4].eq_ignore_ascii_case("providers")
}

#[must_use]
pub const fn is_diagnostic_warming_up(
    configured_at_epoch_secs: i64,
    now_epoch_secs: i64,
    table_materialized: bool,
) -> bool {
    if table_materialized {
        return false;
    }
    let elapsed = now_epoch_secs.saturating_sub(configured_at_epoch_secs);
    elapsed >= 0 && elapsed < DEFAULT_DIAGNOSTIC_WARMING_SECS
}

#[must_use]
pub fn build_mode_transition_table_expr(
    resource_specific_table: &str,
    legacy_present: bool,
    dedicated_present: bool,
) -> Option<String> {
    let clean = resource_specific_table.trim();
    if !is_valid_kql_identifier(clean) {
        return None;
    }
    match (legacy_present, dedicated_present) {
        (true, true) => Some(format!("union isfuzzy=true AzureDiagnostics, {clean}")),
        (false, true) => Some(clean.to_string()),
        (true, false) => Some(String::from("AzureDiagnostics")),
        (false, false) => None,
    }
}

/// Classify a telemetry table or stream before any data query is issued (Zero-Row Metadata First).
/// Uses `config/telemetry-privacy-policy.yaml` as the single runtime source of truth.
#[must_use]
pub fn classify_source_privacy(
    table_name: &str,
    is_catalog_known: bool,
    resource_tags: &BTreeMap<String, String>,
    column_names: &[String],
) -> PrivacyAccessLevel {
    let policy = load_embedded_telemetry_privacy_policy();
    for (k, v) in resource_tags {
        let kl = k.trim().to_ascii_lowercase();
        let vl = v.trim().to_ascii_lowercase();
        if kl == "fdai-log-access" && matches!(vl.as_str(), "deny" | "blocked") {
            return PrivacyAccessLevel::L3DenyGovernancePii;
        }
        if kl == "data-classification"
            && matches!(
                vl.as_str(),
                "pii" | "pci" | "phi" | "restricted" | "confidential-pii"
            )
        {
            return PrivacyAccessLevel::L3DenyGovernancePii;
        }
        if kl == "fdai-log-access" && vl == "aggregate-only" {
            return PrivacyAccessLevel::L2AggregateOnly;
        }
    }

    let tbl_low = table_name.trim().to_ascii_lowercase();
    if tbl_low.is_empty()
        || policy.denied_tables.contains(&tbl_low)
        || DEFAULT_DENIED_PII_TABLES.iter().any(|t| *t == tbl_low)
        || (!is_catalog_known && tbl_low.ends_with("_cl"))
    {
        return PrivacyAccessLevel::L3DenyGovernancePii;
    }

    let has_pii_col = column_names.iter().any(|col| {
        let cl = col.trim().to_ascii_lowercase();
        policy
            .pii_column_heuristics
            .iter()
            .any(|needle| cl.contains(needle.as_str()))
            || DEFAULT_PII_COLUMN_HEURISTICS
                .iter()
                .any(|needle| cl.contains(needle))
    });

    if !is_catalog_known {
        return PrivacyAccessLevel::L3DenyGovernancePii;
    }

    if has_pii_col {
        PrivacyAccessLevel::L1PositiveProjection
    } else {
        PrivacyAccessLevel::L0AllowFull
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchemaAstKqlSpec {
    pub table_name: String,
    pub lookback_minutes: u32,
    pub resource_arm_id_filter: Option<String>,
    pub project_columns: Vec<String>,
    pub aggregate_by_dimensions: Vec<String>,
    pub time_bin_minutes: Option<u32>,
    pub limit_rows: u32,
    pub investigation_l2_query_index: u32,
}

/// Compile a structured SchemaAst into a deterministic read-only KQL query enforcing L0-L4 rules.
/// Rejects L3/L4 directly (zero network calls for L3; L4 requires isolated break-glass path).
pub fn compile_schema_ast_kql(
    spec: &SchemaAstKqlSpec,
    privacy: PrivacyAccessLevel,
    plan_tier: TelemetryPlanTier,
    approved_table_columns: &[String],
    approved_l2_dims: &[String],
) -> Result<String, &'static str> {
    if plan_tier == TelemetryPlanTier::Archive {
        return Err("archive_tier_requires_hil_search_job");
    }
    match privacy {
        PrivacyAccessLevel::L3DenyGovernancePii => return Err("governance_restricted_pii"),
        PrivacyAccessLevel::L4HilBreakGlassOnly => return Err("l4_requires_isolated_breakglass"),
        _ => {}
    }
    if !is_valid_kql_identifier(&spec.table_name) {
        return Err("invalid_table_identifier");
    }
    let lookback = spec.lookback_minutes.clamp(1, 7 * 24 * 60);
    let limit = spec.limit_rows.clamp(1, DEFAULT_MAX_ROWS_CAP);

    let mut query = format!(
        "{}\n| where TimeGenerated >= ago({}m)",
        spec.table_name.trim(),
        lookback
    );

    if let Some(ref arm_id) = spec.resource_arm_id_filter {
        if !is_valid_canonical_arm_resource_id(arm_id) {
            return Err("invalid_resource_id_filter");
        }
        let clean_rid = arm_id.trim().to_ascii_lowercase();
        query.push_str(&format!(
            "\n| where tolower(tostring(_ResourceId)) == '{clean_rid}'"
        ));
    }

    match privacy {
        PrivacyAccessLevel::L2AggregateOnly => {
            if spec.investigation_l2_query_index >= DEFAULT_MAX_L2_QUERIES_PER_INVESTIGATION {
                return Err("l2_differencing_query_budget_exceeded");
            }
            let bin_m = spec
                .time_bin_minutes
                .unwrap_or(DEFAULT_MIN_L2_BIN_MINUTES);
            if bin_m < DEFAULT_MIN_L2_BIN_MINUTES {
                return Err("l2_time_bin_too_fine");
            }
            if spec.aggregate_by_dimensions.is_empty() || spec.aggregate_by_dimensions.len() > 4 {
                return Err("l2_dimensions_required_bounded");
            }
            let mut dims = Vec::new();
            for dim in &spec.aggregate_by_dimensions {
                let d = dim.trim();
                if !is_valid_kql_identifier(d) {
                    return Err("l2_invalid_dimension_identifier");
                }
                let allowed = if approved_l2_dims.is_empty() {
                    DEFAULT_L2_APPROVED_DIMENSIONS
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case(d))
                } else {
                    approved_l2_dims.iter().any(|a| a.eq_ignore_ascii_case(d))
                };
                if !allowed {
                    return Err("l2_dimension_not_in_allowlist");
                }
                dims.push(d.to_string());
            }
            query.push_str(&format!(
                "\n| summarize cohort_count=count() by bin(TimeGenerated, {bin_m}m), {}",
                dims.join(", ")
            ));
            // Enforce k-anonymity at query time as well as post-read.
            query.push_str(&format!(
                "\n| extend cohort_count=iff(cohort_count < {DEFAULT_MIN_COHORT_SIZE}, -1, cohort_count)"
            ));
            query.push_str(&format!("\n| take {limit}"));
        }
        PrivacyAccessLevel::L1PositiveProjection => {
            if approved_table_columns.is_empty() {
                return Err("l1_positive_allowlist_empty");
            }
            let requested = if spec.project_columns.is_empty() {
                approved_table_columns.to_vec()
            } else {
                spec.project_columns.clone()
            };
            let mut safe_cols = Vec::new();
            for col in &requested {
                let c = col.trim();
                if !is_valid_kql_identifier(c) {
                    return Err("l1_invalid_column_identifier");
                }
                let is_approved = approved_table_columns
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(c));
                let looks_dynamic = matches!(
                    c.to_ascii_lowercase().as_str(),
                    "properties" | "additionaldetails" | "customdimensions" | "rawdata" | "body"
                );
                if !is_approved || looks_dynamic {
                    return Err("l1_column_not_in_positive_allowlist");
                }
                safe_cols.push(c.to_string());
            }
            query.push_str(&format!("\n| project {}", safe_cols.join(", ")));
            query.push_str(&format!("\n| take {limit}"));
        }
        PrivacyAccessLevel::L0AllowFull => {
            if !spec.project_columns.is_empty() {
                let mut cols = Vec::new();
                for col in &spec.project_columns {
                    let c = col.trim();
                    if !is_valid_kql_identifier(c) {
                        return Err("l0_invalid_column_identifier");
                    }
                    cols.push(c.to_string());
                }
                query.push_str(&format!("\n| project {}", cols.join(", ")));
            }
            query.push_str(&format!("\n| take {limit}"));
        }
        PrivacyAccessLevel::L3DenyGovernancePii | PrivacyAccessLevel::L4HilBreakGlassOnly => {
            unreachable!()
        }
    }

    validate_kql_query(&query, privacy, plan_tier)?;
    Ok(query)
}

pub(super) fn normalize_kql_whitespace(kql: &str) -> String {
    let mut out = String::with_capacity(kql.len());
    let mut prev_ws = false;
    for ch in kql.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch.to_ascii_lowercase());
            prev_ws = false;
        }
    }
    out.replace("| ", "|").replace("|", " | ")
}

/// Deterministic Zero-I/O KQL query guard enforcing read-only syntax, single-scope isolation,
/// privacy level constraints, and Basic/Auxiliary/Archive plan rules.
pub fn validate_kql_query(
    kql: &str,
    privacy: PrivacyAccessLevel,
    plan_tier: TelemetryPlanTier,
) -> Result<(), &'static str> {
    if plan_tier == TelemetryPlanTier::Archive {
        return Err("archive_tier_requires_hil_search_job");
    }
    if matches!(
        privacy,
        PrivacyAccessLevel::L3DenyGovernancePii | PrivacyAccessLevel::L4HilBreakGlassOnly
    ) {
        return Err("privacy_level_blocks_standard_kql");
    }

    let trimmed = kql.trim();
    if trimmed.is_empty() || trimmed.len() > 8_000 {
        return Err("kql_length_out_of_bounds");
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err("kql_control_characters_forbidden");
    }
    let raw_low = trimmed.to_ascii_lowercase();
    if raw_low.contains("//") || raw_low.contains("/*") || raw_low.contains(';') {
        return Err("kql_forbidden_operator_or_command");
    }
    let low = normalize_kql_whitespace(trimmed);

    // Control commands, mutations, external exfil, script plugins, and dynamic unpackers.
    let forbidden_tokens = [
        ".set",
        ".append",
        ".drop",
        ".alter",
        ".create",
        ".ingest",
        ".delete",
        ".purge",
        ".show",
        "externaldata",
        "external_data",
        "evaluate ",
        "invoke ",
        "bag_unpack",
        "parse_json",
        "http://",
        "https://",
    ];
    if forbidden_tokens.iter().any(|tok| low.contains(tok)) {
        return Err("kql_forbidden_operator_or_command");
    }

    // Cross-scope functions must never appear in query text (even with whitespace before '(').
    let cross_scope_names = ["workspace", "app", "resource", "adx", "arg", "cluster"];
    if cross_scope_names
        .iter()
        .any(|fn_name| contains_spaced_call(&low, fn_name))
    {
        return Err("kql_cross_scope_reference_forbidden");
    }

    // L1 forbids blacklist `project-away`/`project-keep`/`project-rename` and requires positive `| project `.
    if privacy == PrivacyAccessLevel::L1PositiveProjection {
        if low.contains("project-away")
            || low.contains("project-keep")
            || low.contains("project-rename")
        {
            return Err("l1_project_away_blacklist_forbidden");
        }
        if !low.contains(" | project ") {
            return Err("l1_requires_positive_project_clause");
        }
    }

    // L2 requires summarize aggregation.
    if privacy == PrivacyAccessLevel::L2AggregateOnly && !low.contains(" | summarize ") {
        return Err("l2_requires_summarize_aggregation");
    }

    // Basic / Auxiliary plans do not support join, union, or let.
    if matches!(
        plan_tier,
        TelemetryPlanTier::Basic | TelemetryPlanTier::Auxiliary
    ) {
        let unsupported = [" | join", "join ", "union ", " | union", "let "];
        if unsupported.iter().any(|u| low.contains(u)) {
            return Err("basic_or_aux_plan_unsupported_kql_operator");
        }
    }

    // Require bounded row ceiling (`| take ` or `| limit ` or `| top `).
    if !(low.contains(" | take ") || low.contains(" | limit ") || low.contains(" | top ")) {
        return Err("kql_missing_row_limit");
    }

    Ok(())
}

pub(super) fn has_unbounded_regex_matcher(compact_lower: &str) -> bool {
    compact_lower.contains("{}")
        || compact_lower.contains("__name__=~\"")
        || compact_lower.contains("__name__!=\"\"")
        || compact_lower.contains("=~\".*\"")
        || compact_lower.contains("=~\".*?\"")
        || compact_lower.contains("=~\".+\"")
        || compact_lower.contains("=~\".+?\"")
        || compact_lower.contains("!=~\"\"")
        || compact_lower.contains("!=\"\"")
}

/// Deterministic PromQL guard preventing high-cardinality scans and step explosions.
pub fn validate_promql_query(
    promql: &str,
    range_secs: u64,
    step_secs: u64,
    max_range_secs: u64,
) -> Result<(), &'static str> {
    let trimmed = promql.trim();
    if trimmed.is_empty() || trimmed.len() > 2_000 {
        return Err("promql_length_out_of_bounds");
    }
    if range_secs == 0 || range_secs > max_range_secs || step_secs == 0 {
        return Err("promql_range_or_step_out_of_bounds");
    }
    if (range_secs / step_secs).saturating_add(1) > DEFAULT_MAX_PROMQL_DATA_POINTS {
        return Err("promql_step_cardinality_explosion");
    }
    let compact: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if has_unbounded_regex_matcher(&compact) {
        return Err("promql_unfiltered_global_matcher_forbidden");
    }
    let subquery_depth = trimmed.matches("][").count();
    if subquery_depth > 1 {
        return Err("promql_nested_subquery_forbidden");
    }
    Ok(())
}

/// Deterministic LogQL guard for explicitly enrolled `grafana_loki` backends.
pub fn validate_logql_query(
    logql: &str,
    is_source_classified: bool,
    limit: u32,
) -> Result<(), &'static str> {
    if !is_source_classified {
        return Err("unclassified_loki_stream_denied_l3");
    }
    let trimmed = logql.trim();
    if trimmed.is_empty() || trimmed.len() > 2_000 {
        return Err("logql_length_out_of_bounds");
    }
    if trimmed.contains('`') {
        return Err("logql_backtick_forbidden");
    }
    if limit == 0 || limit > DEFAULT_MAX_ROWS_CAP {
        return Err("logql_limit_out_of_bounds");
    }
    let compact: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    if has_unbounded_regex_matcher(&compact) {
        return Err("logql_unbounded_stream_selector_forbidden");
    }
    if !compact.contains('{') || !compact.contains('}') {
        return Err("logql_stream_selector_required");
    }
    Ok(())
}

/// Block `/loki/api/v1/label/{name}/values` enumeration on unclassified streams (metadata leakage).
pub fn validate_loki_label_value_enumeration(
    is_source_classified: bool,
    privacy: PrivacyAccessLevel,
) -> Result<(), &'static str> {
    if !is_source_classified || privacy >= PrivacyAccessLevel::L3DenyGovernancePii {
        return Err("loki_label_value_enumeration_forbidden");
    }
    Ok(())
}

/// L4 Break-Glass isolation contract check: forbids external LLM, local LLM, chat DB, cache, export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct L4BreakGlassSessionPolicy {
    pub approved_by_role: String,
    pub session_ttl_secs: i64,
    pub allow_external_llm: bool,
    pub allow_local_llm: bool,
    pub allow_chat_history_persist: bool,
    pub allow_cache: bool,
    pub allow_export: bool,
}

pub fn validate_l4_breakglass_isolation(
    session: &L4BreakGlassSessionPolicy,
) -> Result<(), &'static str> {
    let role = session.approved_by_role.trim().to_ascii_lowercase();
    if !matches!(role.as_str(), "approver" | "owner" | "dpo") {
        return Err("l4_requires_approver_owner_or_dpo");
    }
    if session.session_ttl_secs <= 0 || session.session_ttl_secs > DEFAULT_L4_MAX_TTL_SECS {
        return Err("l4_ttl_out_of_bounds");
    }
    if session.allow_external_llm
        || session.allow_local_llm
        || session.allow_chat_history_persist
        || session.allow_cache
        || session.allow_export
    {
        return Err("l4_isolation_boundary_violated");
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LogAnalyticsResponseHealth {
    pub has_partial_error: bool,
    pub truncated: bool,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

/// Azure Log Analytics can return HTTP 200 with a `PartialError` object in JSON.
/// Never mistake a partial/truncated response for a complete healthy zero-row result.
#[must_use]
pub fn parse_log_analytics_response_health(payload: &Value) -> LogAnalyticsResponseHealth {
    parse_log_analytics_response_health_with_limit(payload, DEFAULT_MAX_ROWS_CAP as usize)
}

#[must_use]
pub fn parse_log_analytics_response_health_with_limit(
    payload: &Value,
    row_limit: usize,
) -> LogAnalyticsResponseHealth {
    let mut out = LogAnalyticsResponseHealth::default();
    if let Some(err) = payload.get("error") {
        if err.is_object() {
            let code = err
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("PartialError")
                .to_string();
            let msg = err
                .get("message")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned);
            let low = code.to_ascii_lowercase();
            out.has_partial_error = true;
            if low.contains("truncat") || low.contains("partial") {
                out.truncated = true;
            }
            out.error_code = Some(code);
            out.error_message = msg;
        }
    }
    let effective_limit = row_limit.clamp(1, DEFAULT_MAX_ROWS_CAP as usize);
    if let Some(tables) = payload.get("tables").and_then(Value::as_array) {
        for tbl in tables {
            if let Some(rows) = tbl.get("rows").and_then(Value::as_array) {
                if rows.len() >= effective_limit {
                    out.truncated = true;
                }
            }
        }
    }
    out
}

/// Drop L2 cohort buckets smaller than `min_cohort_size` (k-anonymity) completely so rare bucket
/// dimensions/time bins cannot disclose event existence; return `(safe_buckets, dropped_count)`.
#[must_use]
pub fn suppress_small_cohorts(
    buckets: &[(String, u64)],
    min_cohort_size: u64,
) -> (Vec<(String, u64)>, usize) {
    let floor = min_cohort_size.max(DEFAULT_MIN_COHORT_SIZE);
    let mut kept = Vec::new();
    let mut dropped = 0usize;
    for (label, count) in buckets {
        if *count < floor {
            dropped += 1;
        } else {
            kept.push((label.clone(), *count));
        }
    }
    (kept, dropped)
}

/// Apply an operator downgrade strictly monotonically: never weaken L3 (deny) or L4 (break-glass)
/// into an executable lower privacy tier.
#[must_use]
pub const fn apply_monotonic_privacy_downgrade(
    current: PrivacyAccessLevel,
    downgraded_target: PrivacyAccessLevel,
) -> PrivacyAccessLevel {
    match current {
        PrivacyAccessLevel::L3DenyGovernancePii | PrivacyAccessLevel::L4HilBreakGlassOnly => {
            current
        }
        _ => {
            if downgraded_target as u8 > current as u8 {
                downgraded_target
            } else {
                current
            }
        }
    }
}

/// Ephemeral session-keyed HMAC-SHA256 (RFC 2104) built strictly over pure Rust SHA-256.
#[must_use]
pub fn pseudonymize_with_session_key(session_key: &[u8], value: &str) -> String {
    let mut key_block = [0u8; 64];
    if session_key.len() > 64 {
        let hashed = sha256_bytes(session_key);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..session_key.len()].copy_from_slice(session_key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }
    let mut inner = Vec::with_capacity(64 + value.len());
    inner.extend_from_slice(&ipad);
    inner.extend_from_slice(value.as_bytes());
    let inner_hash = sha256_bytes(&inner);

    let mut outer = Vec::with_capacity(64 + 32);
    outer.extend_from_slice(&opad);
    outer.extend_from_slice(&inner_hash);
    format!("hmac:{}", &sha256_hex(&outer)[..24])
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRedactionResult {
    pub sanitized: String,
    pub redactions_applied: usize,
    pub unredactable_sensitive_detected: bool,
}

/// Deterministic post-read redactor for `InputTrustOrigin::UntrustedLogPayload`.
/// Detects case-insensitive private key/PEM blocks and JSON-embedded secrets/PII so sensitive
/// values never leak into LLM context or receipts.
#[must_use]
pub fn redact_untrusted_log_payload(raw: &str) -> LogRedactionResult {
    let low_full = raw.to_ascii_lowercase();
    if (low_full.contains("-----begin ") && low_full.contains("private key-----"))
        || low_full.contains("-----begin pgp private key block-----")
    {
        return LogRedactionResult {
            sanitized: String::from("[REDACTED:PRIVATE_KEY_BLOCK_ROUTED_TO_HIL]"),
            redactions_applied: 1,
            unredactable_sensitive_detected: true,
        };
    }

    let mut out = String::with_capacity(raw.len());
    let mut count = 0usize;
    let mut mask_next_secret = false;

    for (idx, tok) in raw
        .split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | '{' | '}' | '[' | ']' | ';'))
        .enumerate()
    {
        if tok.is_empty() {
            continue;
        }
        if idx > 0 && !out.is_empty() {
            out.push(' ');
        }
        let low = tok.to_ascii_lowercase();
        if mask_next_secret {
            out.push_str("[REDACTED:TOKEN]");
            count += 1;
            mask_next_secret = false;
            continue;
        }
        if low == "bearer" || low == "authorization:" || low == "x-api-key:" || low == "api-key:" {
            out.push_str(tok);
            mask_next_secret = true;
            continue;
        }
        if low.starts_with("eyj") && tok.matches('.').count() == 2 && tok.len() > 24 {
            out.push_str("[REDACTED:JWT]");
            count += 1;
            continue;
        }
        if low.contains("accountkey=")
            || low.contains("sharedaccesskey=")
            || low.contains("sig=")
            || low.contains("instrumentationkey=")
            || low.contains("password=")
            || low.contains("client_secret")
            || low.contains("api_key=")
            || low.contains("api-key=")
            || low.contains("apikey=")
            || low.contains("access_token")
        {
            out.push_str("[REDACTED:SECRET_KV]");
            count += 1;
            continue;
        }
        if looks_like_email(tok) {
            out.push_str("[REDACTED:EMAIL]");
            count += 1;
            continue;
        }
        if looks_like_kr_rrn(tok) {
            out.push_str("[REDACTED:RRN]");
            count += 1;
            continue;
        }
        if looks_like_phone_number(tok) {
            out.push_str("[REDACTED:PHONE]");
            count += 1;
            continue;
        }
        if looks_like_payment_card(tok) {
            out.push_str("[REDACTED:CARD]");
            count += 1;
            continue;
        }
        out.push_str(tok);
    }

    LogRedactionResult {
        sanitized: out,
        redactions_applied: count,
        unredactable_sensitive_detected: false,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DenialDisposition {
    DenyPermanent,
    DenyUntilTtl,
    DenyWithDowngrade,
    DenyOnce,
    Revoked,
    GrantedExternally,
}

impl DenialDisposition {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DenyPermanent => "deny_permanent",
            Self::DenyUntilTtl => "deny_until_ttl",
            Self::DenyWithDowngrade => "deny_with_downgrade",
            Self::DenyOnce => "deny_once",
            Self::Revoked => "revoked",
            Self::GrantedExternally => "granted_externally",
        }
    }

    #[must_use]
    pub fn parse_disposition(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "deny_permanent" => Some(Self::DenyPermanent),
            "deny_until_ttl" => Some(Self::DenyUntilTtl),
            "deny_with_downgrade" => Some(Self::DenyWithDowngrade),
            "deny_once" => Some(Self::DenyOnce),
            "revoked" => Some(Self::Revoked),
            "granted_externally" => Some(Self::GrantedExternally),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionDecisionRecord {
    pub permission_fingerprint: String,
    pub disposition: DenialDisposition,
    pub downgraded_mode: Option<String>,
    pub policy_revision: String,
    pub role_assignment_etag: String,
    pub incident_id: Option<String>,
    pub expires_at_epoch_secs: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionSuppressionOutcome {
    AllowRequestOrProbe,
    SuppressPermanent,
    SuppressUntilTtl,
    SuppressForIncident,
    DowngradeTo(String),
    ReevaluateRevisionChanged,
}

/// Transient auth/throttling/transport errors must NEVER be recorded as permanent denials.
#[must_use]
pub const fn is_transient_non_denial_http_status(http_status: u16) -> bool {
    matches!(http_status, 401 | 408 | 429 | 500..=599)
}

#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn compute_permission_fingerprint(
    principal_id: &str,
    tenant_id: &str,
    scope_arm_id: &str,
    actions: &[String],
    target_backend: &str,
    data_classification: &str,
    policy_revision: &str,
    role_assignment_etag: &str,
) -> String {
    let mut sorted_actions: Vec<String> = actions
        .iter()
        .map(|a| a.trim().to_ascii_lowercase())
        .filter(|a| !a.is_empty())
        .collect();
    sorted_actions.sort();
    sorted_actions.dedup();
    let canonical = format!(
        "v1|{}|{}|{}|{}|{}|{}|{}|{}",
        principal_id.trim().to_ascii_lowercase(),
        tenant_id.trim().to_ascii_lowercase(),
        scope_arm_id.trim().to_ascii_lowercase(),
        sorted_actions.join(","),
        target_backend.trim().to_ascii_lowercase(),
        data_classification.trim().to_ascii_uppercase(),
        policy_revision.trim(),
        role_assignment_etag.trim(),
    );
    sha256_hex(canonical.as_bytes())
}

#[must_use]
pub fn evaluate_permission_suppression(
    record: &PermissionDecisionRecord,
    now_epoch_secs: i64,
    current_policy_revision: &str,
    current_role_assignment_etag: &str,
    current_incident_id: Option<&str>,
) -> PermissionSuppressionOutcome {
    if matches!(
        record.disposition,
        DenialDisposition::Revoked | DenialDisposition::GrantedExternally
    ) {
        return PermissionSuppressionOutcome::AllowRequestOrProbe;
    }
    if record.policy_revision != current_policy_revision
        || (!current_role_assignment_etag.is_empty()
            && !record.role_assignment_etag.is_empty()
            && record.role_assignment_etag != current_role_assignment_etag)
    {
        return PermissionSuppressionOutcome::ReevaluateRevisionChanged;
    }
    match record.disposition {
        DenialDisposition::DenyPermanent => PermissionSuppressionOutcome::SuppressPermanent,
        DenialDisposition::DenyUntilTtl => {
            if record
                .expires_at_epoch_secs
                .is_some_and(|exp| now_epoch_secs < exp)
            {
                PermissionSuppressionOutcome::SuppressUntilTtl
            } else {
                PermissionSuppressionOutcome::AllowRequestOrProbe
            }
        }
        DenialDisposition::DenyWithDowngrade => PermissionSuppressionOutcome::DowngradeTo(
            record
                .downgraded_mode
                .clone()
                .unwrap_or_else(|| String::from("L2:aggregate_only")),
        ),
        DenialDisposition::DenyOnce => {
            if let (Some(rec_inc), Some(cur_inc)) =
                (record.incident_id.as_deref(), current_incident_id)
            {
                if rec_inc == cur_inc {
                    return PermissionSuppressionOutcome::SuppressForIncident;
                }
            }
            PermissionSuppressionOutcome::AllowRequestOrProbe
        }
        DenialDisposition::Revoked | DenialDisposition::GrantedExternally => {
            PermissionSuppressionOutcome::AllowRequestOrProbe
        }
    }
}

pub(super) fn extract_arm_segment<'a>(lower_arm_id: &'a str, marker: &str) -> Option<&'a str> {
    let needle = format!("/{marker}/");
    let idx = lower_arm_id.find(&needle)?;
    let tail = &lower_arm_id[idx + needle.len()..];
    let seg = tail.split('/').next().unwrap_or("").trim();
    if seg.is_empty() { None } else { Some(seg) }
}

pub(super) fn extract_https_origin(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split('/').next()?;
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('\\')
        || authority.chars().any(char::is_whitespace)
    {
        return None;
    }
    Some(format!("https://{}", authority.to_ascii_lowercase()))
}

pub(super) fn is_cgnat_100_64(host: &str) -> bool {
    host.strip_prefix("100.")
        .and_then(|rest| rest.split('.').next())
        .and_then(|oct| oct.parse::<u8>().ok())
        .is_some_and(|n| (64..=127).contains(&n))
}

pub(super) fn is_non_dotted_or_obfuscated_ip(host: &str) -> bool {
    let h = host.trim_end_matches('.');
    if h.is_empty() {
        return true;
    }
    if h.bytes().all(|b| b.is_ascii_digit()) {
        return true;
    }
    if h.starts_with("0x") || h.starts_with("0X") {
        return true;
    }
    let parts: Vec<&str> = h.split('.').collect();
    let all_numeric_like = parts.iter().all(|p| {
        !p.is_empty()
            && (p.bytes().all(|b| b.is_ascii_digit())
                || p.starts_with("0x")
                || p.starts_with("0X"))
    });
    all_numeric_like && (parts.len() < 4 || parts.iter().any(|p| p.len() > 1 && p.starts_with('0')))
}

pub(super) fn is_private_or_metadata_origin(origin: &str) -> bool {
    let host_port = origin.strip_prefix("https://").unwrap_or(origin);
    let host = host_port
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.');
    let is_rfc1918_172 = host
        .strip_prefix("172.")
        .and_then(|rest| rest.split('.').next())
        .and_then(|oct| oct.parse::<u8>().ok())
        .is_some_and(|n| (16..=31).contains(&n));
    host.is_empty()
        || host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host == "168.63.129.16"
        || host.starts_with("0.")
        || host.starts_with("127.")
        || host.starts_with("169.254.")
        || host.starts_with("10.")
        || host.starts_with("192.168.")
        || is_rfc1918_172
        || is_cgnat_100_64(host)
        || is_non_dotted_or_obfuscated_ip(host)
        || host.starts_with('[')
}

pub(super) fn is_valid_kql_identifier(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 128 {
        return false;
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(super) fn contains_spaced_call(haystack_lower: &str, fn_name: &str) -> bool {
    let bytes = haystack_lower.as_bytes();
    let needle = fn_name.as_bytes();
    let mut start = 0usize;
    while let Some(pos) = haystack_lower[start..].find(fn_name) {
        let abs = start + pos;
        let left_ok = abs == 0
            || !(bytes[abs - 1].is_ascii_alphanumeric() || bytes[abs - 1] == b'_');
        if left_ok {
            let mut idx = abs + needle.len();
            while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if idx < bytes.len() && bytes[idx] == b'(' {
                return true;
            }
        }
        start = abs + needle.len();
    }
    false
}

pub(super) fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    let hex = sha256_hex(input);
    let mut out = [0u8; 32];
    for (i, chunk) in hex.as_bytes().as_chunks::<2>().0.iter().take(32).enumerate() {
        let hi = hex_nibble(chunk[0]);
        let lo = hex_nibble(chunk[1]);
        out[i] = (hi << 4) | lo;
    }
    out
}

pub(super) fn hex_nibble(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

pub(super) fn looks_like_email(tok: &str) -> bool {
    let clean = tok.trim_matches(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '@' | '.' | '_' | '-' | '+'));
    if let Some((local, domain)) = clean.split_once('@') {
        !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
    } else {
        false
    }
}

pub(super) fn looks_like_kr_rrn(tok: &str) -> bool {
    let clean = tok.trim_matches(|c: char| !c.is_ascii_digit() && c != '-');
    let Some((left, right)) = clean.split_once('-') else {
        return false;
    };
    left.len() == 6
        && right.len() == 7
        && left.bytes().all(|b| b.is_ascii_digit())
        && right.bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn looks_like_phone_number(tok: &str) -> bool {
    let clean = tok.trim_matches(|c: char| !c.is_ascii_digit() && c != '-' && c != '+');
    let digits: usize = clean.bytes().filter(u8::is_ascii_digit).count();
    let dashes = clean.matches('-').count();
    (dashes >= 2 && (9..=13).contains(&digits))
        || (clean.starts_with("+82") && (10..=13).contains(&digits))
}

pub(super) fn looks_like_payment_card(tok: &str) -> bool {
    let clean = tok.trim_matches(|c: char| !c.is_ascii_digit() && c != '-');
    let digits: Vec<u8> = clean
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| b - b'0')
        .collect();
    if !(13..=19).contains(&digits.len()) {
        return false;
    }
    // Only flag 4-group hyphenated cards or Luhn-valid 15-16 digit card PANs.
    let mut sum = 0u32;
    let mut dbl = false;
    for &d in digits.iter().rev() {
        let mut v = d as u32;
        if dbl {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
        dbl = !dbl;
    }
    sum.is_multiple_of(10) && (clean.matches('-').count() == 3 || (15..=16).contains(&digits.len()))
}

// ---------------------------------------------------------------------------
// Wave 2 + Wave 3 Zero-I/O Telemetry Governance Extensions
// ---------------------------------------------------------------------------

/// Map Workspace-based Application Insights table names to Classic App Insights table names.
#[must_use]
pub fn map_workspace_table_to_classic_app_insights(table_name: &str) -> Option<&'static str> {
    match table_name.trim().to_ascii_lowercase().as_str() {
        "apprequests" | "requests" => Some("requests"),
        "appexceptions" | "exceptions" => Some("exceptions"),
        "appdependencies" | "dependencies" => Some("dependencies"),
        "apptraces" | "traces" => Some("traces"),
        "appavailabilityresults" | "availabilityresults" => Some("availabilityResults"),
        "appmetrics" | "custommetrics" => Some("customMetrics"),
        "apppageviews" | "pageviews" => Some("pageViews"),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelemetryNetworkPosture {
    PublicAllowed,
    PrivateLinkReachable,
    AmplsPrivateOnlyBlocked,
    PublicQueryDisabled,
}

impl TelemetryNetworkPosture {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PublicAllowed => "public_allowed",
            Self::PrivateLinkReachable => "private_link_reachable",
            Self::AmplsPrivateOnlyBlocked => "ampls_private_only_blocked",
            Self::PublicQueryDisabled => "public_query_disabled",
        }
    }
}

/// Distinguish AMPLS PrivateOnly network blocks and `publicNetworkAccessForQuery: Disabled`
/// from IAM `forbidden_403`.
#[must_use]
pub fn classify_telemetry_network_posture(
    public_network_access_for_query: &str,
    ampls_query_mode: Option<&str>,
    workspace_enrolled_in_ampls: bool,
    caller_inside_ampls_vnet: bool,
) -> TelemetryNetworkPosture {
    let pub_disabled = public_network_access_for_query
        .trim()
        .eq_ignore_ascii_case("disabled");
    let ampls_private_only = ampls_query_mode
        .is_some_and(|m| m.trim().eq_ignore_ascii_case("privateonly"));

    if ampls_private_only && (!workspace_enrolled_in_ampls || !caller_inside_ampls_vnet) {
        return TelemetryNetworkPosture::AmplsPrivateOnlyBlocked;
    }
    if pub_disabled {
        if workspace_enrolled_in_ampls && caller_inside_ampls_vnet {
            return TelemetryNetworkPosture::PrivateLinkReachable;
        }
        return TelemetryNetworkPosture::PublicQueryDisabled;
    }
    if workspace_enrolled_in_ampls && caller_inside_ampls_vnet {
        TelemetryNetworkPosture::PrivateLinkReachable
    } else {
        TelemetryNetworkPosture::PublicAllowed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelemetryDeltaKind {
    DiagnosticSettingsChanged,
    AppInsightsChanged,
    DcrOrAssociationChanged,
    WorkspaceOrAmplsChanged,
    ResourceLifecycleChanged,
    Irrelevant,
}

impl TelemetryDeltaKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DiagnosticSettingsChanged => "diagnostic_settings_changed",
            Self::AppInsightsChanged => "app_insights_changed",
            Self::DcrOrAssociationChanged => "dcr_or_association_changed",
            Self::WorkspaceOrAmplsChanged => "workspace_or_ampls_changed",
            Self::ResourceLifecycleChanged => "resource_lifecycle_changed",
            Self::Irrelevant => "irrelevant",
        }
    }
}

/// Classify 3-way delta events (Event Grid / ARG `resourcechanges` / Activity Log) so only affected
/// resources and workspaces trigger targeted cache invalidation.
#[must_use]
pub fn classify_telemetry_delta_operation(
    operation_name: &str,
    resource_type: &str,
) -> TelemetryDeltaKind {
    let op = operation_name.trim().to_ascii_lowercase();
    let rt = resource_type.trim().to_ascii_lowercase();
    if op.contains("diagnosticsettings") || rt.contains("diagnosticsettings") {
        return TelemetryDeltaKind::DiagnosticSettingsChanged;
    }
    if op.contains("microsoft.insights/components") || rt == "microsoft.insights/components" {
        return TelemetryDeltaKind::AppInsightsChanged;
    }
    if op.contains("datacollectionrule")
        || rt.contains("datacollectionrule")
        || op.contains("datacollectionendpoint")
    {
        return TelemetryDeltaKind::DcrOrAssociationChanged;
    }
    if op.contains("operationalinsights/workspaces")
        || rt == "microsoft.operationalinsights/workspaces"
        || op.contains("privatelinkscopes")
        || rt == "microsoft.insights/privatelinkscopes"
        || rt == "microsoft.monitor/accounts"
    {
        return TelemetryDeltaKind::WorkspaceOrAmplsChanged;
    }
    if op.ends_with("/write")
        || op.ends_with("/delete")
        || op == "create"
        || op == "update"
        || op == "delete"
    {
        return TelemetryDeltaKind::ResourceLifecycleChanged;
    }
    TelemetryDeltaKind::Irrelevant
}
