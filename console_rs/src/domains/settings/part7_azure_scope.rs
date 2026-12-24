//! Azure scope onboarding: which subscriptions, and optionally which resource groups inside
//! each subscription, FDAI observes.
//!
//! The saved model is one entry per subscription:
//! `{ subscriptionId, mode: "all" | "resourceGroups", resourceGroups: [] }`.
//! `mode = all` deliberately differs from "every resource group checked": it also covers
//! resource groups created later, so it must carry an empty `resourceGroups` list.
//!
//! Saving a scope records an operator preference only. It grants no Azure role, mutates no
//! managed resource, and carries no execution authority. Listing uses the server's read-only
//! Azure CLI session; when that source is absent the response is a typed unavailable state and
//! never a synthesized list.

use super::part7b_azure_subscription_listing::{
    list_cli_subscriptions, merge_arm_and_cli_subscriptions,
};
use super::*;
use futures_util::stream::{FuturesUnordered, StreamExt};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

pub(super) const AZURE_SCOPE_KV_KEY: &str = "settings:onboarding:azure-scope:v1";
pub(super) const AZURE_SCOPE_PANEL: &str = "settings-scope";
pub(super) const MAX_SCOPE_SUBSCRIPTIONS: usize = 256;
pub(super) const MAX_SCOPE_RESOURCE_GROUPS: usize = 200;
pub(super) const MAX_RESOURCE_GROUP_NAME_CHARS: usize = 90;
pub(super) const MAX_SCOPE_PAYLOAD_BYTES: usize = 1_048_576;
const AZ_LIST_TIMEOUT: Duration = Duration::from_secs(20);
const AZ_PRINCIPAL_TIMEOUT: Duration = Duration::from_secs(6);
const AZ_ROLE_TIMEOUT: Duration = Duration::from_secs(8);
const AZ_ROLE_TOTAL_BUDGET: Duration = Duration::from_secs(20);
const MAX_ROLE_LOOKUPS: usize = 64;
const MAX_ROLE_NAME_CHARS: usize = 64;
const MAX_ASSIGNEE_CHARS: usize = 256;
const MAX_AZ_STDOUT_BYTES: usize = 4 * 1_048_576;
const MAX_CONCURRENT_AZ_LISTS: usize = 3;
const ARM_SCOPE_CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_RG_CACHE_ENTRIES: usize = 64;

static AZ_LIST_SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();
static ARM_SCOPE_ADAPTER: OnceLock<Result<fdai_adapter_cloud::KeylessAzureAdapter, String>> =
    OnceLock::new();
static AZURE_SCOPE_SUBS_CACHE: OnceLock<tokio::sync::RwLock<Option<(Instant, Value)>>> =
    OnceLock::new();
static AZURE_SCOPE_RG_CACHE: OnceLock<tokio::sync::RwLock<BTreeMap<String, (Instant, Value)>>> =
    OnceLock::new();
static AZURE_ROLE_DEF_CACHE: OnceLock<tokio::sync::RwLock<BTreeMap<String, String>>> =
    OnceLock::new();

/// Whether a subscription is covered entirely or only through named resource groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum AzureScopeMode {
    #[serde(rename = "all")]
    All,
    #[serde(rename = "resourceGroups")]
    ResourceGroups,
}

/// One saved scope entry. Unknown fields are rejected so no other scope type can slip in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AzureScopeEntry {
    #[serde(rename = "subscriptionId")]
    pub(super) subscription_id: String,
    pub(super) mode: AzureScopeMode,
    #[serde(rename = "resourceGroups", default)]
    pub(super) resource_groups: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AzureScopeSaveRequest {
    pub(super) scopes: Vec<AzureScopeEntry>,
    /// Also observe every other subscription Core can read, including ones created later.
    #[serde(rename = "autoInclude", default)]
    pub(super) auto_include: bool,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct AzureScopeSubscriptionsQuery {
    #[serde(default)]
    pub(super) refresh: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct AzureScopeResourceGroupQuery {
    pub(super) subscription_id: Option<String>,
    #[serde(default)]
    pub(super) refresh: Option<String>,
}

/// Typed validation failure. `code()` is the stable machine reason returned to the Console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AzureScopeError {
    NoSubscription,
    TooManySubscriptions,
    InvalidSubscriptionId,
    DuplicateSubscription,
    ResourceGroupsNotAllowedForAll,
    ResourceGroupRequired,
    TooManyResourceGroups,
    InvalidResourceGroupName,
    DuplicateResourceGroup,
    PayloadTooLarge,
}

impl AzureScopeError {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::NoSubscription => "subscription_required",
            Self::TooManySubscriptions => "too_many_subscriptions",
            Self::InvalidSubscriptionId => "invalid_subscription_id",
            Self::DuplicateSubscription => "duplicate_subscription",
            Self::ResourceGroupsNotAllowedForAll => "resource_groups_not_allowed_for_all",
            Self::ResourceGroupRequired => "resource_group_required",
            Self::TooManyResourceGroups => "too_many_resource_groups",
            Self::InvalidResourceGroupName => "invalid_resource_group_name",
            Self::DuplicateResourceGroup => "duplicate_resource_group",
            Self::PayloadTooLarge => "scope_payload_too_large",
        }
    }
}

/// Canonical lowercase subscription id when `raw` is an 8-4-4-4-12 hexadecimal GUID.
///
/// The strict shape is also what makes the value safe to pass as one Azure CLI argument.
pub(super) fn normalize_subscription_id(raw: &str) -> Option<String> {
    let value = raw.trim();
    if value.len() != 36 {
        return None;
    }
    for (index, byte) in value.bytes().enumerate() {
        let is_dash_slot = matches!(index, 8 | 13 | 18 | 23);
        if is_dash_slot != (byte == b'-') {
            return None;
        }
        if !is_dash_slot && !byte.is_ascii_hexdigit() {
            return None;
        }
    }
    Some(value.to_ascii_lowercase())
}

/// Azure resource-group naming rule: 1-90 characters, letters, digits, `_`, `-`, `.`, `(`, `)`,
/// and no trailing period.
pub(super) fn is_valid_resource_group_name(name: &str) -> bool {
    let count = name.chars().count();
    if count == 0 || count > MAX_RESOURCE_GROUP_NAME_CHARS || name.ends_with('.') {
        return false;
    }
    name.chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '(' | ')'))
}

/// Validates and canonicalizes a scope set before it is stored or returned.
///
/// Subscription ids become lowercase; resource-group names keep their casing but are compared
/// case-insensitively, as Azure does. Any violation rejects the whole set (fail closed).
pub(super) fn normalize_azure_scopes(
    entries: Vec<AzureScopeEntry>,
) -> Result<Vec<AzureScopeEntry>, AzureScopeError> {
    if entries.is_empty() {
        return Err(AzureScopeError::NoSubscription);
    }
    if entries.len() > MAX_SCOPE_SUBSCRIPTIONS {
        return Err(AzureScopeError::TooManySubscriptions);
    }
    let mut seen_subscriptions: BTreeSet<String> = BTreeSet::new();
    let mut normalized = Vec::with_capacity(entries.len());
    for entry in entries {
        let subscription_id = normalize_subscription_id(&entry.subscription_id)
            .ok_or(AzureScopeError::InvalidSubscriptionId)?;
        if !seen_subscriptions.insert(subscription_id.clone()) {
            return Err(AzureScopeError::DuplicateSubscription);
        }
        let resource_groups = match entry.mode {
            AzureScopeMode::All => {
                if !entry.resource_groups.is_empty() {
                    return Err(AzureScopeError::ResourceGroupsNotAllowedForAll);
                }
                Vec::new()
            }
            AzureScopeMode::ResourceGroups => {
                if entry.resource_groups.is_empty() {
                    return Err(AzureScopeError::ResourceGroupRequired);
                }
                if entry.resource_groups.len() > MAX_SCOPE_RESOURCE_GROUPS {
                    return Err(AzureScopeError::TooManyResourceGroups);
                }
                let mut seen_groups: BTreeSet<String> = BTreeSet::new();
                let mut groups = Vec::with_capacity(entry.resource_groups.len());
                for raw in entry.resource_groups {
                    let name = raw.trim().to_string();
                    if !is_valid_resource_group_name(&name) {
                        return Err(AzureScopeError::InvalidResourceGroupName);
                    }
                    if !seen_groups.insert(name.to_lowercase()) {
                        return Err(AzureScopeError::DuplicateResourceGroup);
                    }
                    groups.push(name);
                }
                groups
            }
        };
        normalized.push(AzureScopeEntry {
            subscription_id,
            mode: entry.mode,
            resource_groups,
        });
    }
    let encoded = serde_json::to_vec(&normalized).map_err(|_| AzureScopeError::PayloadTooLarge)?;
    if encoded.len() > MAX_SCOPE_PAYLOAD_BYTES {
        return Err(AzureScopeError::PayloadTooLarge);
    }
    Ok(normalized)
}

/// Counts shown on the onboarding card: subscriptions, whole-subscription entries, and the
/// total number of explicitly named resource groups.
pub(super) fn azure_scope_summary(scopes: &[AzureScopeEntry]) -> Value {
    let whole = scopes
        .iter()
        .filter(|s| s.mode == AzureScopeMode::All)
        .count();
    let groups: usize = scopes.iter().map(|s| s.resource_groups.len()).sum();
    json!({
        "subscriptions": scopes.len(),
        "whole_subscriptions": whole,
        "resource_groups": groups
    })
}

/// Parses a stored `state_kv` record back into the typed model, re-validating it.
pub(super) fn parse_stored_azure_scopes(stored: &Value) -> Option<Vec<AzureScopeEntry>> {
    let raw = stored.get("scopes")?.clone();
    let entries: Vec<AzureScopeEntry> = serde_json::from_value(raw).ok()?;
    normalize_azure_scopes(entries).ok()
}

/// The record written by a save. `autoInclude` is always present, so Core can tell an operator's
/// choice from the scope it wrote itself at first start.
pub(super) fn azure_scope_record(scopes: &[AzureScopeEntry], auto_include: bool) -> Value {
    json!({ "version": 1, "scopes": scopes, "autoInclude": auto_include })
}

pub(super) fn stored_auto_include(stored: &Value) -> bool {
    stored.get("autoInclude").and_then(Value::as_bool) == Some(true)
}

/// The record written by a disconnect: an explicit marker plus an empty scope list.
///
/// It is a tombstone rather than a row delete so the audit trail keeps the transition and a
/// later read reports a measured "not connected" state instead of an invalid record.
pub(super) fn azure_scope_disconnect_record() -> Value {
    json!({ "version": 1, "scopes": [], "disconnected": true })
}

/// True only for the exact disconnect tombstone; any other empty or malformed record stays invalid.
pub(super) fn is_azure_scope_disconnect_record(stored: &Value) -> bool {
    stored.get("disconnected").and_then(Value::as_bool) == Some(true)
        && stored
            .get("scopes")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
}

fn scope_state_response(
    source: &str,
    measurement_status: &str,
    scopes: &[AzureScopeEntry],
    auto_include: bool,
    updated_at: Option<&str>,
    writes_enabled: bool,
) -> Response {
    settings_json_response(
        StatusCode::OK,
        json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": source,
            "measurement_status": measurement_status,
            "connected": !scopes.is_empty(),
            "scopes": scopes,
            "auto_include": auto_include,
            "summary": azure_scope_summary(scopes),
            "updated_at": updated_at,
            "writes_enabled": writes_enabled,
            "execution_authority": false
        }),
    )
}

pub(super) async fn api_settings_azure_scope_get(State(state): State<AppState>) -> Response {
    let writes_enabled = state.db.settings_mutations_allowed();
    if !state.db.is_configured() {
        return scope_state_response("unconfigured", "not-measured", &[], false, None, writes_enabled);
    }
    match repos::settings::fetch_kv_exact(&state.db, AZURE_SCOPE_KV_KEY).await {
        Ok(Some((stored, updated_at))) => match parse_stored_azure_scopes(&stored) {
            Some(scopes) => scope_state_response(
                "state_kv",
                "measured",
                &scopes,
                stored_auto_include(&stored),
                Some(&updated_at),
                writes_enabled,
            ),
            None if is_azure_scope_disconnect_record(&stored) => scope_state_response(
                "state_kv",
                "measured",
                &[],
                false,
                Some(&updated_at),
                writes_enabled,
            ),
            None => scope_state_response(
                "state_kv",
                "invalid-record",
                &[],
                false,
                Some(&updated_at),
                writes_enabled,
            ),
        },
        Ok(None) => {
            let env_scopes: Vec<AzureScopeEntry> = ["FDAI_AZURE_SUBSCRIPTION_IDS", "FDAI_AZURE_SUBSCRIPTION_ID", "AZURE_SUBSCRIPTION_ID"]
                .iter()
                .find_map(|k| {
                    std::env::var(k).ok().map(|raw| {
                        raw.split([',', ';', ' '])
                            .filter_map(normalize_subscription_id)
                            .map(|sid| AzureScopeEntry {
                                subscription_id: sid,
                                mode: AzureScopeMode::All,
                                resource_groups: Vec::new(),
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .filter(|v| !v.is_empty())
                .unwrap_or_default();
            if env_scopes.is_empty() {
                scope_state_response("state_kv", "measured", &[], false, None, writes_enabled)
            } else {
                scope_state_response("env-default", "measured", &env_scopes, false, None, writes_enabled)
            }
        }
        Err(_) => scope_state_response("state_kv", "unavailable", &[], false, None, writes_enabled),
    }
}

fn scope_rejection(reason: &str) -> Response {
    settings_json_response(
        StatusCode::BAD_REQUEST,
        json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "error": "invalid_azure_scope",
            "reason": reason,
            "message": "Azure scope was not saved. Fix the reported selection and retry.",
            "persisted": false
        }),
    )
}

pub(super) async fn api_settings_azure_scope_put(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(AZURE_SCOPE_PANEL, status, code),
    };
    let request: AzureScopeSaveRequest = match serde_json::from_value(body) {
        Ok(request) => request,
        Err(_) => return scope_rejection("malformed_scope_request"),
    };
    let auto_include = request.auto_include;
    let scopes = match normalize_azure_scopes(request.scopes) {
        Ok(scopes) => scopes,
        Err(error) => return scope_rejection(error.code()),
    };
    let summary = azure_scope_summary(&scopes);

    if state.db.settings_mutations_allowed() {
        let record = azure_scope_record(&scopes, auto_include);
        let idem = extract_idempotency_key(&headers, "settings-azure-scope-put");
        return match state
            .db
            .execute_audited_kv_mutation(
                AZURE_SCOPE_KV_KEY,
                &record.to_string(),
                &verified_actor,
                "settings.onboarding.azure_scope_put",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                mirror_azure_scopes_to_effective_scope(&state.db, &scopes, &idem).await;
                settings_json_response(
                    StatusCode::OK,
                    json!({
                        "domain": "settings",
                        "panel": AZURE_SCOPE_PANEL,
                        "source": "state_kv",
                        "validated": true,
                        "persisted": true,
                        "connected": true,
                        "scopes": scopes,
                        "auto_include": auto_include,
                        "summary": summary,
                        "receipt": receipt,
                        "execution_authority": false
                    }),
                )
            }
            Err(error) => settings_persistence_failure(AZURE_SCOPE_PANEL, &error),
        };
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": "local-validator",
            "validated": true,
            "persisted": false,
            "connected": false,
            "scopes": scopes,
            "auto_include": auto_include,
            "summary": summary,
            "execution_authority": false
        }),
    )
}

/// Disconnects the Azure scope: the saved selection is replaced by an audited tombstone and the
/// Console returns to the not-connected state.
///
/// Like saving, this records an operator preference only. It removes no Azure role assignment,
/// touches no managed resource, and is idempotent: disconnecting an already disconnected scope
/// writes the same tombstone again.
pub(super) async fn api_settings_azure_scope_delete(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Response {
    let verified_actor = match verify_settings_mutation_auth(&headers, state.db.is_configured(), false).await {
        Ok(actor) => actor,
        Err((status, code)) => return settings_auth_error_response(AZURE_SCOPE_PANEL, status, code),
    };
    let empty: [AzureScopeEntry; 0] = [];
    let summary = azure_scope_summary(&empty);
    if state.db.settings_mutations_allowed() {
        let idem = extract_idempotency_key(&headers, "settings-azure-scope-delete");
        return match state
            .db
            .execute_audited_kv_mutation(
                AZURE_SCOPE_KV_KEY,
                &azure_scope_disconnect_record().to_string(),
                &verified_actor,
                "settings.onboarding.azure_scope_disconnect",
                &idem,
            )
            .await
        {
            Ok(receipt) => {
                mirror_azure_scopes_to_effective_scope(&state.db, &empty, &idem).await;
                settings_json_response(
                    StatusCode::OK,
                    json!({
                        "domain": "settings",
                        "panel": AZURE_SCOPE_PANEL,
                        "source": "state_kv",
                        "disconnected": true,
                        "persisted": true,
                        "connected": false,
                        "scopes": [],
                        "summary": summary,
                        "receipt": receipt,
                        "execution_authority": false
                    }),
                )
            }
            Err(error) => settings_persistence_failure(AZURE_SCOPE_PANEL, &error),
        };
    }

    settings_json_response(
        StatusCode::OK,
        json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": "local-validator",
            "disconnected": false,
            "persisted": false,
            "connected": false,
            "scopes": [],
            "summary": summary,
            "execution_authority": false
        }),
    )
}

async fn mirror_azure_scopes_to_effective_scope(
    db: &crate::db::DbHandle,
    scopes: &[AzureScopeEntry],
    idem_base: &str,
) {
    const EFFECTIVE_SCOPE_KEY: &str = "operator-projection:operations:scope.effective";
    let existing = repos::settings::fetch_kv_exact(db, EFFECTIVE_SCOPE_KEY)
        .await
        .ok()
        .flatten()
        .map(|(v, _)| v)
        .unwrap_or_else(|| json!({}));
    let action = existing
        .get("action")
        .cloned()
        .unwrap_or_else(|| json!({ "axis": "action", "entries": [] }));
    let executor_boundary = existing.get("executor_boundary").cloned().unwrap_or_else(|| {
        json!({
            "note": "Execution scope is governed separately from inventory observation scope.",
            "resource_groups": []
        })
    });
    let mut entries: Vec<Value> = Vec::new();
    for s in scopes {
        if matches!(s.mode, AzureScopeMode::ResourceGroups) && !s.resource_groups.is_empty() {
            for rg in &s.resource_groups {
                entries.push(json!({
                    "subscription": s.subscription_id,
                    "address": format!("{}/{}", s.subscription_id, rg),
                    "level": "resource_group",
                    "resource_group": rg,
                    "state": "included"
                }));
            }
        } else {
            entries.push(json!({
                "subscription": s.subscription_id,
                "address": s.subscription_id,
                "level": "subscription",
                "resource_group": Value::Null,
                "state": "included"
            }));
        }
    }
    let merged = json!({
        "monitoring": {
            "axis": "monitoring",
            "entries": entries
        },
        "action": action,
        "executor_boundary": executor_boundary
    });
    let mirror_idem = format!("{idem_base}:effective-scope-mirror");
    let _ = db
        .execute_audited_kv_mutation(
            EFFECTIVE_SCOPE_KEY,
            &merged.to_string(),
            "console-v1-operator",
            "settings.onboarding.effective_scope_mirror",
            &mirror_idem,
        )
        .await;
}

fn azure_listing_unavailable(reason: &str) -> Response {
    settings_json_response(
        StatusCode::SERVICE_UNAVAILABLE,
        json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": "azure-cli",
            "measurement_status": "not-measured",
            "error": "azure_listing_unavailable",
            "reason": reason
        }),
    )
}

/// Runs one bounded read-only `az ... -o json` call and returns its parsed JSON document.
///
/// Every call shares one small semaphore, is killed when its deadline passes, and reports a
/// stable machine reason instead of the CLI's stderr, which can carry tenant details.
async fn run_az_json(args: &[&str], limit: Duration) -> Result<Value, &'static str> {
    let semaphore = AZ_LIST_SEMAPHORE.get_or_init(|| Semaphore::new(MAX_CONCURRENT_AZ_LISTS));
    let _permit = semaphore
        .acquire()
        .await
        .map_err(|_| "azure_cli_unavailable")?;
    let output = timeout(
        limit,
        tokio::process::Command::new("az")
            .kill_on_drop(true)
            .args(args)
            .output(),
    )
    .await
    .map_err(|_| "azure_cli_timeout")?
    .map_err(|_| "azure_cli_unavailable")?;
    if !output.status.success() {
        return Err("azure_cli_failed");
    }
    if output.stdout.len() > MAX_AZ_STDOUT_BYTES {
        return Err("azure_cli_output_too_large");
    }
    serde_json::from_slice::<Value>(&output.stdout).map_err(|_| "azure_cli_output_invalid")
}

/// Runs one bounded read-only `az ... -o json` listing and returns its JSON array.
pub(super) async fn run_az_list(args: &[&str]) -> Result<Vec<Value>, &'static str> {
    match run_az_json(args, AZ_LIST_TIMEOUT).await? {
        Value::Array(rows) => Ok(rows),
        _ => Err("azure_cli_output_invalid"),
    }
}

/// Privilege of the signed-in principal on one subscription, ordered weakest first.
///
/// `Other` covers custom and specialised built-in roles whose reach the Console cannot rank;
/// it is reported as-is and never treated as insufficient on a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AzureScopeRoleLevel {
    None,
    Reader,
    Other,
    Contributor,
    Owner,
}

impl AzureScopeRoleLevel {
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Reader => "reader",
            Self::Other => "other",
            Self::Contributor => "contributor",
            Self::Owner => "owner",
        }
    }

    /// Stable reason a measured level blocks observation onboarding, or `None` when it is sufficient.
    ///
    /// Least-privilege `Reader` (including custom `* Reader` roles such as `FDAI Reader v1`)
    /// is sufficient for read-only discovery and diagnostics onboarding; write/remediation
    /// capability is tracked separately via `remediation_capability()`.
    pub(super) fn insufficient_reason(self) -> Option<&'static str> {
        match self {
            Self::None => Some("no_role_assignment"),
            Self::Reader | Self::Other | Self::Contributor | Self::Owner => None,
        }
    }

    pub(super) fn remediation_capability(self) -> &'static str {
        match self {
            Self::Owner | Self::Contributor => "write-capable",
            Self::Reader => "read-only",
            Self::Other => "custom",
            Self::None => "none",
        }
    }
}

/// Outcome of one subscription's role lookup. A failed lookup is never turned into a role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AzureRoleLookup {
    Measured {
        level: AzureScopeRoleLevel,
        role: Option<String>,
    },
    NotMeasured(&'static str),
}

/// Reduces the role-definition names assigned on one subscription to the strongest level.
///
/// `Owner`, `Contributor`, and `Reader` are matched exactly; any other name ending in
/// ` Reader` and the versioned `FDAI Reader v<N>` roles are read-only too. `AcrPull` only pulls
/// registry images, so it is reported only when no other role is assigned and never hides one.
/// Ties keep the alphabetically first name so the result is stable.
pub(super) fn classify_role_names<'a>(names: impl IntoIterator<Item = &'a str>) -> AzureRoleLookup {
    let mut best_level = AzureScopeRoleLevel::None;
    let mut best_role: Option<String> = None;
    let mut has_registry_pull = false;
    for raw in names {
        let name = raw.trim();
        if name.is_empty() || has_control_chars(name) {
            continue;
        }
        if name.eq_ignore_ascii_case("AcrPull") {
            has_registry_pull = true;
            continue;
        }
        let (level, label) = if name.eq_ignore_ascii_case("Owner") {
            (AzureScopeRoleLevel::Owner, String::from("Owner"))
        } else if name.eq_ignore_ascii_case("Contributor") {
            (
                AzureScopeRoleLevel::Contributor,
                String::from("Contributor"),
            )
        } else if name.eq_ignore_ascii_case("Reader") {
            (AzureScopeRoleLevel::Reader, String::from("Reader"))
        } else {
            let label: String = name.chars().take(MAX_ROLE_NAME_CHARS).collect();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(" reader") || is_versioned_fdai_reader(&lower) {
                (AzureScopeRoleLevel::Reader, label)
            } else {
                (AzureScopeRoleLevel::Other, label)
            }
        };
        let replaces = level > best_level
            || (level == best_level && best_role.as_ref().is_none_or(|current| label < *current));
        if replaces {
            best_level = level;
            best_role = Some(label);
        }
    }
    if best_role.is_none() && has_registry_pull {
        best_level = AzureScopeRoleLevel::Other;
        best_role = Some(String::from("AcrPull"));
    }
    AzureRoleLookup::Measured {
        level: best_level,
        role: best_role,
    }
}

/// `FDAI Reader v1`, optionally with an environment suffix; expects a lowercased name.
fn is_versioned_fdai_reader(lower: &str) -> bool {
    lower
        .strip_prefix("fdai reader v")
        .is_some_and(|version| version.starts_with(|c: char| c.is_ascii_digit()))
}

/// Whether `value` is safe to pass as the single `--assignee` argument: a bounded sign-in name
/// or application id that cannot be read as another CLI option.
pub(super) fn is_safe_assignee(value: &str) -> bool {
    let count = value.chars().count();
    count > 0
        && count <= MAX_ASSIGNEE_CHARS
        && value.chars().next().is_some_and(char::is_alphanumeric)
        && value
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '@' | '.' | '_' | '-' | '#'))
}

/// Resolves the principal behind the server's Azure CLI session: the directory object id when
/// Microsoft Graph answers, otherwise the account's sign-in name or application id.
async fn resolve_signed_in_principal() -> Result<String, &'static str> {
    if let Ok(Value::String(object_id)) = run_az_json(
        &[
            "ad",
            "signed-in-user",
            "show",
            "--query",
            "id",
            "--only-show-errors",
            "-o",
            "json",
        ],
        AZ_PRINCIPAL_TIMEOUT,
    )
    .await
    {
        // Object ids share the subscription id's GUID shape, so the same strict check applies.
        if let Some(object_id) = normalize_subscription_id(&object_id) {
            return Ok(object_id);
        }
    }
    match run_az_json(
        &[
            "account",
            "show",
            "--query",
            "user.name",
            "--only-show-errors",
            "-o",
            "json",
        ],
        AZ_PRINCIPAL_TIMEOUT,
    )
    .await
    {
        Ok(Value::String(name)) if is_safe_assignee(name.trim()) => Ok(name.trim().to_string()),
        Ok(_) => Err("azure_principal_unresolved"),
        Err(reason) => Err(reason),
    }
}

/// Looks up the signed-in principal's subscription-level role for each id, read-only.
///
/// Each call has its own deadline and the whole batch shares one budget. A subscription whose
/// lookup fails, times out, or exceeds the batch limit is reported as not measured.
async fn lookup_subscription_roles(
    subscription_ids: &[String],
) -> BTreeMap<String, AzureRoleLookup> {
    let mut out: BTreeMap<String, AzureRoleLookup> = BTreeMap::new();
    if subscription_ids.is_empty() {
        return out;
    }
    let principal = match resolve_signed_in_principal().await {
        Ok(principal) => principal,
        Err(reason) => {
            for id in subscription_ids {
                out.insert(id.clone(), AzureRoleLookup::NotMeasured(reason));
            }
            return out;
        }
    };
    let measured_count = subscription_ids.len().min(MAX_ROLE_LOOKUPS);
    let (measured_ids, skipped_ids) = subscription_ids.split_at(measured_count);
    for id in skipped_ids {
        out.insert(
            id.clone(),
            AzureRoleLookup::NotMeasured("role_lookup_limit"),
        );
    }
    let principal = principal.as_str();
    let mut pending: FuturesUnordered<_> = measured_ids
        .iter()
        .map(|id| async move {
            let result = run_az_json(
                &[
                    "role",
                    "assignment",
                    "list",
                    "--assignee",
                    principal,
                    "--subscription",
                    id.as_str(),
                    "--include-inherited",
                    "--include-groups",
                    "--query",
                    "[].roleDefinitionName",
                    "--only-show-errors",
                    "-o",
                    "json",
                ],
                AZ_ROLE_TIMEOUT,
            )
            .await;
            let lookup = match result {
                Ok(Value::Array(rows)) => {
                    classify_role_names(rows.iter().filter_map(Value::as_str))
                }
                Ok(_) => AzureRoleLookup::NotMeasured("azure_cli_output_invalid"),
                Err(reason) => AzureRoleLookup::NotMeasured(reason),
            };
            (id.clone(), lookup)
        })
        .collect();
    let deadline = tokio::time::Instant::now() + AZ_ROLE_TOTAL_BUDGET;
    while let Ok(Some((id, lookup))) = tokio::time::timeout_at(deadline, pending.next()).await {
        out.insert(id, lookup);
    }
    // Dropping the unfinished lookups kills their child processes (`kill_on_drop`).
    drop(pending);
    for id in measured_ids {
        out.entry(id.clone())
            .or_insert(AzureRoleLookup::NotMeasured("azure_cli_timeout"));
    }
    out
}

/// Projects `az account list` rows into the Console contract, joined with the measured roles.
///
/// A subscription stays visible but unselectable, with a stable reason, when it is not
/// `Enabled`, when the principal holds no role on it, or when the strongest role is read-only.
/// A role that could not be measured is reported as such and never blocks or invents a value.
pub(super) fn project_subscriptions(
    rows: &[Value],
    roles: &BTreeMap<String, AzureRoleLookup>,
) -> Vec<Value> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for row in rows {
        let Some(id) = row
            .get("id")
            .and_then(Value::as_str)
            .and_then(normalize_subscription_id)
        else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !has_control_chars(s))
            .unwrap_or(id.as_str())
            .chars()
            .take(MAX_ID_LEN)
            .collect::<String>();
        let state = row
            .get("state")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| {
                !s.is_empty() && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric())
            })
            .unwrap_or("Unknown");
        let enabled = state == "Enabled";
        let lookup = roles.get(&id);
        let (role, role_level, role_status, role_reason) = match lookup {
            Some(AzureRoleLookup::Measured { level, role }) => {
                (json!(role), json!(level.code()), "measured", Value::Null)
            }
            Some(AzureRoleLookup::NotMeasured(reason)) => {
                (Value::Null, Value::Null, "not-measured", json!(reason))
            }
            None if enabled => (
                Value::Null,
                Value::Null,
                "not-measured",
                json!("role_lookup_skipped"),
            ),
            None => (
                Value::Null,
                Value::Null,
                "not-measured",
                json!("subscription_not_enabled"),
            ),
        };
        let unavailable_reason = if !enabled {
            Some("subscription_not_enabled")
        } else if let Some(AzureRoleLookup::Measured { level, .. }) = lookup {
            level.insufficient_reason()
        } else {
            None
        };
        let (read_only_observation, remediation_capability) = match lookup {
            Some(AzureRoleLookup::Measured { level, .. }) => (
                *level == AzureScopeRoleLevel::Reader,
                json!(level.remediation_capability()),
            ),
            _ => (false, Value::Null),
        };
        out.push(json!({
            "subscriptionId": id,
            "displayName": name,
            "state": state,
            "selectable": unavailable_reason.is_none(),
            "unavailableReason": unavailable_reason,
            "role": role,
            "roleLevel": role_level,
            "roleStatus": role_status,
            "roleReason": role_reason,
            "readOnlyObservation": read_only_observation,
            "remediationCapability": remediation_capability
        }));
    }
    out
}

/// Ids of the `Enabled` subscriptions in a projection: the only ones worth a role lookup.
pub(super) fn enabled_subscription_ids(subscriptions: &[Value]) -> Vec<String> {
    subscriptions
        .iter()
        .filter(|s| s.get("state").and_then(Value::as_str) == Some("Enabled"))
        .filter_map(|s| s.get("subscriptionId").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// `measured` when every enabled subscription has a measured role, `partial` when only some
/// do, and `not-measured` otherwise.
pub(super) fn role_measurement_status(subscriptions: &[Value]) -> &'static str {
    let enabled: Vec<&Value> = subscriptions
        .iter()
        .filter(|s| s.get("state").and_then(Value::as_str) == Some("Enabled"))
        .collect();
    let measured = enabled
        .iter()
        .filter(|s| s.get("roleStatus").and_then(Value::as_str) == Some("measured"))
        .count();
    if measured == 0 {
        "not-measured"
    } else if measured == enabled.len() {
        "measured"
    } else {
        "partial"
    }
}

/// Projects `az group list` rows, dropping any name that fails the resource-group rule.
pub(super) fn project_resource_groups(rows: &[Value]) -> Vec<Value> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for row in rows {
        let Some(name) = row
            .get("name")
            .and_then(Value::as_str)
            .filter(|n| is_valid_resource_group_name(n))
        else {
            continue;
        };
        if !seen.insert(name.to_lowercase()) {
            continue;
        }
        let location = row.get("location").and_then(Value::as_str).filter(|l| {
            !l.is_empty() && l.len() <= 64 && l.chars().all(|c| c.is_ascii_alphanumeric())
        });
        out.push(json!({ "name": name, "location": location }));
    }
    out
}

fn should_bypass_cache(refresh: Option<&str>) -> bool {
    refresh.is_some_and(|v| {
        let trimmed = v.trim();
        trimmed == "1"
            || trimmed.eq_ignore_ascii_case("true")
            || trimmed.eq_ignore_ascii_case("yes")
    })
}

fn shared_arm_scope_adapter() -> Option<&'static fdai_adapter_cloud::KeylessAzureAdapter> {
    ARM_SCOPE_ADAPTER
        .get_or_init(|| {
            fdai_adapter_cloud::KeylessAzureAdapter::try_new(None).map_err(String::from)
        })
        .as_ref()
        .ok()
}

fn decode_base64url_segment(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len() * 3 / 4);
    let mut acc: u32 = 0;
    let mut bits: u8 = 0;
    for byte in input.bytes() {
        let val = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

async fn acquire_scope_arm_bearer(
    adapter: &'static fdai_adapter_cloud::KeylessAzureAdapter,
) -> Result<String, String> {
    let in_cloud_identity_env = std::env::var_os("AZURE_FEDERATED_TOKEN_FILE").is_some()
        || std::env::var_os("IDENTITY_ENDPOINT").is_some();
    if !in_cloud_identity_env {
        if let Ok((tok, _)) = adapter
            .acquire_bearer_token_for_mode(
                "https://management.azure.com",
                fdai_adapter_cloud::model_provisioning::AzureAuthMode::SignedInUser,
                None,
                None,
            )
            .await
        {
            return Ok(tok);
        }
    }
    adapter
        .acquire_bearer_token("https://management.azure.com", None)
        .await
}

fn extract_jwt_claim(bearer: &str, key: &str) -> Option<String> {
    let mut parts = bearer.trim().split('.');
    let _header = parts.next()?;
    let payload_b64 = parts.next()?;
    let decoded = decode_base64url_segment(payload_b64)?;
    let claims: Value = serde_json::from_slice(&decoded).ok()?;
    claims
        .get(key)
        .and_then(Value::as_str)
        .and_then(normalize_subscription_id)
}

/// Extracts the signed-in principal object id (`oid`) from an ARM JWT payload without spawning
/// an additional `az ad signed-in-user show` subprocess.
pub(super) fn extract_jwt_oid(bearer: &str) -> Option<String> {
    extract_jwt_claim(bearer, "oid")
}

pub(super) fn builtin_azure_role_name(role_def_id: &str) -> Option<&'static str> {
    let guid = role_def_id.rsplit('/').next()?.trim().to_ascii_lowercase();
    match guid.as_str() {
        "8e3af657-a8ff-443c-a75c-2fe8c4bcb635" => Some("Owner"),
        "b24988ac-6180-42a0-ab88-20f7382dd24c" => Some("Contributor"),
        "acdd72a7-3385-48ef-bd42-f606fba81ae7" => Some("Reader"),
        "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9" => Some("User Access Administrator"),
        "f58310d9-a9f6-439a-9e8d-f62e7b41a168" => Some("Role Based Access Control Administrator"),
        "43d0d8ad-25c7-4714-9337-8ba259a9fe05" => Some("Monitoring Reader"),
        "749f88d5-cbae-40b8-bcfc-e573ddc772fa" => Some("Monitoring Contributor"),
        "39bc4728-0917-49c7-9d2c-d95423bc2eb4" => Some("Security Reader"),
        "fb1c8493-542b-48eb-b624-b4c8fea62acd" => Some("Security Admin"),
        "73c42c96-874c-492b-b04d-ab87d138a893" => Some("Log Analytics Reader"),
        "92aaf0da-9dab-42b6-94a3-d43ce8d16293" => Some("Log Analytics Contributor"),
        "72fafb9e-0641-4937-9268-a91bfd8191a3" => Some("Cost Management Reader"),
        "434105ed-43f6-45c7-a02f-909b2ba83430" => Some("Cost Management Contributor"),
        "4d97b98b-1d4f-4787-a291-c67834d212e7" => Some("Network Contributor"),
        "2a2b9908-6ea1-4ae2-8e65-a410df84e7d1" => Some("Storage Blob Data Reader"),
        "ba92f5b4-2d11-453d-a403-e96b0029c9fe" => Some("Storage Blob Data Contributor"),
        "21090545-7ca7-4776-b22c-e363652d74d2" => Some("Key Vault Reader"),
        "00482a5a-887f-4fb3-b363-3b7fe8e74483" => Some("Key Vault Administrator"),
        "4abbcc35-e782-43d8-92c5-2d3f1bd2253f" => {
            Some("Azure Kubernetes Service Cluster User Role")
        }
        "0ab0b1a8-8aac-4efd-b8c2-3ee1fb270be8" => {
            Some("Azure Kubernetes Service Cluster Admin Role")
        }
        "7f6c6a51-bcf8-42ba-9220-52d62157d7db" => Some("Azure Kubernetes Service RBAC Reader"),
        "3498e952-d568-435e-9b2c-8d77e338d7f7" => Some("Azure Kubernetes Service RBAC Admin"),
        "b1ff04bb-8a4e-4dc4-8eb5-8693973ce19b" => {
            Some("Azure Kubernetes Service RBAC Cluster Admin")
        }
        _ => None,
    }
}

pub(super) fn normalize_arm_subscription_row(row: &Value) -> Option<Value> {
    let id = row
        .get("subscriptionId")
        .or_else(|| row.get("id"))
        .and_then(Value::as_str)
        .and_then(normalize_subscription_id)?;
    let name = row
        .get("displayName")
        .or_else(|| row.get("name"))
        .and_then(Value::as_str)
        .unwrap_or(id.as_str());
    let state = row
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or("Unknown");
    Some(json!({
        "id": id,
        "name": name,
        "state": state
    }))
}

async fn resolve_role_definition_name_via_arm(
    adapter: &'static fdai_adapter_cloud::KeylessAzureAdapter,
    bearer: &str,
    role_def_id: &str,
) -> Option<String> {
    if let Some(builtin) = builtin_azure_role_name(role_def_id) {
        return Some(builtin.to_string());
    }
    let clean_path = role_def_id.trim();
    if !clean_path.starts_with('/') || clean_path.contains("..") || clean_path.contains('?') {
        return None;
    }
    let cache = AZURE_ROLE_DEF_CACHE.get_or_init(|| tokio::sync::RwLock::new(BTreeMap::new()));
    if let Some(cached) = cache.read().await.get(clean_path).cloned() {
        return Some(cached);
    }
    let path = format!("{clean_path}?api-version=2022-04-01");
    let obj = adapter
        .arm_get_object_with_bearer(&path, bearer)
        .await
        .ok()?;
    let role_name = obj
        .pointer("/properties/roleName")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && !has_control_chars(s))?
        .chars()
        .take(MAX_ROLE_NAME_CHARS)
        .collect::<String>();
    let mut guard = cache.write().await;
    if guard.len() < 256 {
        guard.insert(clean_path.to_string(), role_name.clone());
    }
    Some(role_name)
}

async fn lookup_subscription_roles_via_arm(
    adapter: &'static fdai_adapter_cloud::KeylessAzureAdapter,
    bearer: &str,
    oid: &str,
    subscription_ids: &[String],
) -> BTreeMap<String, AzureRoleLookup> {
    let mut out = BTreeMap::new();
    let measured_ids = &subscription_ids[..subscription_ids.len().min(MAX_ROLE_LOOKUPS)];
    let mut pending: FuturesUnordered<_> = measured_ids
        .iter()
        .map(|id| {
            let sub_id = id.clone();
            let bearer = bearer.to_string();
            let oid = oid.to_string();
            async move {
                let path = format!(
                    "/subscriptions/{sub_id}/providers/Microsoft.Authorization/roleAssignments?api-version=2022-04-01&$filter=assignedTo('{oid}')"
                );
                let lookup = match timeout(
                    AZ_ROLE_TIMEOUT,
                    adapter.arm_get_paginated_with_bearer(&path, &bearer, 4),
                )
                .await
                {
                    Ok(Ok(rows)) => {
                        let mut role_names: Vec<String> = Vec::new();
                        for row in &rows {
                            if let Some(def_id) = row
                                .pointer("/properties/roleDefinitionId")
                                .and_then(Value::as_str)
                            {
                                if let Some(name) =
                                    resolve_role_definition_name_via_arm(adapter, &bearer, def_id)
                                        .await
                                {
                                    role_names.push(name);
                                }
                            }
                        }
                        classify_role_names(role_names.iter().map(String::as_str))
                    }
                    Ok(Err(_)) => AzureRoleLookup::NotMeasured("azure_arm_role_lookup_failed"),
                    Err(_) => AzureRoleLookup::NotMeasured("azure_cli_timeout"),
                };
                (sub_id, lookup)
            }
        })
        .collect();
    let deadline = tokio::time::Instant::now() + AZ_ROLE_TOTAL_BUDGET;
    while let Ok(Some((id, lookup))) = tokio::time::timeout_at(deadline, pending.next()).await {
        out.insert(id, lookup);
    }
    drop(pending);
    for id in measured_ids {
        out.entry(id.clone())
            .or_insert(AzureRoleLookup::NotMeasured("azure_cli_timeout"));
    }
    out
}

async fn fetch_subscriptions_via_arm() -> Result<Vec<Value>, String> {
    let adapter =
        shared_arm_scope_adapter().ok_or_else(|| String::from("arm_adapter_unavailable"))?;
    let (bearer_res, cli_rows_res) =
        tokio::join!(acquire_scope_arm_bearer(adapter), list_cli_subscriptions());
    let bearer = bearer_res?;
    let token_tid = extract_jwt_claim(&bearer, "tid");
    let cli_rows = cli_rows_res.unwrap_or_default();
    let rows = match adapter
        .arm_get_paginated_with_bearer("/subscriptions?api-version=2022-12-01", &bearer, 5)
        .await
    {
        Ok(arm_rows) => merge_arm_and_cli_subscriptions(&arm_rows, cli_rows, token_tid.as_deref()),
        Err(_) if !cli_rows.is_empty() => cli_rows,
        Err(reason) => return Err(reason),
    };
    let unranked = project_subscriptions(&rows, &BTreeMap::new());
    let enabled_ids = enabled_subscription_ids(&unranked);
    let sub_tenants: BTreeMap<String, String> = rows
        .iter()
        .filter_map(|r| {
            let sid = r
                .get("id")
                .or_else(|| r.get("subscriptionId"))
                .and_then(Value::as_str)
                .and_then(normalize_subscription_id)?;
            let tid = r
                .get("tenantId")
                .and_then(Value::as_str)
                .and_then(normalize_subscription_id)?;
            Some((sid, tid))
        })
        .collect();
    let mut roles = if let Some(oid) = extract_jwt_oid(&bearer) {
        let same_tenant_ids: Vec<String> = enabled_ids
            .iter()
            .filter(|sid| match (&token_tid, sub_tenants.get(*sid)) {
                (Some(tt), Some(st)) => tt == st,
                _ => true,
            })
            .cloned()
            .collect();
        let mut arm_roles =
            lookup_subscription_roles_via_arm(adapter, &bearer, &oid, &same_tenant_ids).await;
        for sid in &enabled_ids {
            arm_roles
                .entry(sid.clone())
                .or_insert(AzureRoleLookup::NotMeasured("other_tenant_subscription"));
        }
        arm_roles
    } else {
        lookup_subscription_roles(&enabled_ids).await
    };
    for sid in &enabled_ids {
        roles
            .entry(sid.clone())
            .or_insert(AzureRoleLookup::NotMeasured("role_lookup_skipped"));
    }
    Ok(project_subscriptions(&rows, &roles))
}

async fn fetch_resource_groups_via_arm(subscription_id: &str) -> Result<Vec<Value>, String> {
    let adapter =
        shared_arm_scope_adapter().ok_or_else(|| String::from("arm_adapter_unavailable"))?;
    let bearer = acquire_scope_arm_bearer(adapter).await?;
    let path = format!("/subscriptions/{subscription_id}/resourcegroups?api-version=2021-04-01");
    let rows = adapter
        .arm_get_paginated_with_bearer(&path, &bearer, 5)
        .await?;
    Ok(project_resource_groups(&rows))
}

pub(super) async fn api_settings_azure_scope_subscriptions(
    Query(query): Query<AzureScopeSubscriptionsQuery>,
) -> Response {
    let bypass_cache = should_bypass_cache(query.refresh.as_deref());
    let cache = AZURE_SCOPE_SUBS_CACHE.get_or_init(|| tokio::sync::RwLock::new(None));
    if !bypass_cache {
        let guard = cache.read().await;
        if let Some((ts, cached)) = guard.as_ref() {
            if ts.elapsed() < ARM_SCOPE_CACHE_TTL {
                return settings_json_response(StatusCode::OK, cached.clone());
            }
        }
    }

    if let Ok(subscriptions) =
        super::part8_azure_scope_proxy::fetch_subscriptions_via_core_proxy().await
    {
        let payload = json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": "core-control-plane-uami",
            "measurement_status": "measured",
            "role_measurement_status": role_measurement_status(&subscriptions),
            "total": subscriptions.len(),
            "subscriptions": subscriptions
        });
        *cache.write().await = Some((Instant::now(), payload.clone()));
        return settings_json_response(StatusCode::OK, payload);
    }

    if let Ok(subscriptions) = fetch_subscriptions_via_arm().await {
        let payload = json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": "azure-arm",
            "measurement_status": "measured",
            "role_measurement_status": role_measurement_status(&subscriptions),
            "total": subscriptions.len(),
            "subscriptions": subscriptions
        });
        *cache.write().await = Some((Instant::now(), payload.clone()));
        return settings_json_response(StatusCode::OK, payload);
    }

    match list_cli_subscriptions().await {
        Ok(rows) => {
            let unranked = project_subscriptions(&rows, &BTreeMap::new());
            let roles = lookup_subscription_roles(&enabled_subscription_ids(&unranked)).await;
            let subscriptions = project_subscriptions(&rows, &roles);
            let payload = json!({
                "domain": "settings",
                "panel": AZURE_SCOPE_PANEL,
                "source": "azure-cli",
                "measurement_status": "measured",
                "role_measurement_status": role_measurement_status(&subscriptions),
                "total": subscriptions.len(),
                "subscriptions": subscriptions
            });
            *cache.write().await = Some((Instant::now(), payload.clone()));
            settings_json_response(StatusCode::OK, payload)
        }
        Err(reason) => azure_listing_unavailable(reason),
    }
}

pub(super) async fn api_settings_azure_scope_resource_groups(
    Query(query): Query<AzureScopeResourceGroupQuery>,
) -> Response {
    let Some(subscription_id) = query
        .subscription_id
        .as_deref()
        .and_then(normalize_subscription_id)
    else {
        return scope_rejection(AzureScopeError::InvalidSubscriptionId.code());
    };
    let bypass_cache = should_bypass_cache(query.refresh.as_deref());
    let cache = AZURE_SCOPE_RG_CACHE.get_or_init(|| tokio::sync::RwLock::new(BTreeMap::new()));
    if !bypass_cache {
        let guard = cache.read().await;
        if let Some((ts, cached)) = guard.get(&subscription_id) {
            if ts.elapsed() < ARM_SCOPE_CACHE_TTL {
                return settings_json_response(StatusCode::OK, cached.clone());
            }
        }
    }

    if let Ok(resource_groups) =
        super::part8_azure_scope_proxy::fetch_resource_groups_via_core_proxy(&subscription_id).await
    {
        let payload = json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": "core-control-plane-uami",
            "measurement_status": "measured",
            "subscriptionId": subscription_id,
            "total": resource_groups.len(),
            "resourceGroups": resource_groups
        });
        let mut guard = cache.write().await;
        if guard.len() >= MAX_RG_CACHE_ENTRIES && !guard.contains_key(&subscription_id) {
            guard.clear();
        }
        guard.insert(subscription_id, (Instant::now(), payload.clone()));
        return settings_json_response(StatusCode::OK, payload);
    }

    if let Ok(resource_groups) = fetch_resource_groups_via_arm(&subscription_id).await {
        let payload = json!({
            "domain": "settings",
            "panel": AZURE_SCOPE_PANEL,
            "source": "azure-arm",
            "measurement_status": "measured",
            "subscriptionId": subscription_id,
            "total": resource_groups.len(),
            "resourceGroups": resource_groups
        });
        let mut guard = cache.write().await;
        if guard.len() >= MAX_RG_CACHE_ENTRIES && !guard.contains_key(&subscription_id) {
            guard.clear();
        }
        guard.insert(subscription_id, (Instant::now(), payload.clone()));
        return settings_json_response(StatusCode::OK, payload);
    }

    match run_az_list(&[
        "group",
        "list",
        "--subscription",
        subscription_id.as_str(),
        "--only-show-errors",
        "-o",
        "json",
    ])
    .await
    {
        Ok(rows) => {
            let resource_groups = project_resource_groups(&rows);
            let payload = json!({
                "domain": "settings",
                "panel": AZURE_SCOPE_PANEL,
                "source": "azure-cli",
                "measurement_status": "measured",
                "subscriptionId": subscription_id,
                "total": resource_groups.len(),
                "resourceGroups": resource_groups
            });
            let mut guard = cache.write().await;
            if guard.len() >= MAX_RG_CACHE_ENTRIES && !guard.contains_key(&subscription_id) {
                guard.clear();
            }
            guard.insert(subscription_id, (Instant::now(), payload.clone()));
            settings_json_response(StatusCode::OK, payload)
        }
        Err(reason) => azure_listing_unavailable(reason),
    }
}

#[cfg(test)]
mod azure_scope_tests {
    use super::*;

    const SUB_A: &str = "00000000-0000-0000-0000-00000000000a";
    const SUB_B: &str = "00000000-0000-0000-0000-00000000000b";

    fn entry(id: &str, mode: AzureScopeMode, groups: &[&str]) -> AzureScopeEntry {
        AzureScopeEntry {
            subscription_id: id.to_string(),
            mode,
            resource_groups: groups.iter().map(|g| (*g).to_string()).collect(),
        }
    }

    #[test]
    fn auto_include_is_optional_on_input_and_always_recorded() {
        let read = |body| serde_json::from_value::<AzureScopeSaveRequest>(body).map(|r| r.auto_include);
        assert_eq!(read(json!({"scopes": []})).ok(), Some(false));
        assert_eq!(read(json!({"scopes": [], "autoInclude": true})).ok(), Some(true));
        assert!(read(json!({"scopes": [], "auto_include": true})).is_err());

        for choice in [true, false] {
            let record = azure_scope_record(&[], choice);
            assert_eq!(record["autoInclude"], json!(choice));
            assert_eq!(stored_auto_include(&record), choice);
        }
        assert!(!stored_auto_include(&json!({"version": 1, "scopes": []})));
    }

    #[test]
    fn scope_entry_serializes_with_the_agreed_field_names() {
        let value = serde_json::to_value(entry(SUB_A, AzureScopeMode::ResourceGroups, &["rg-app"]))
            .unwrap_or(Value::Null);
        assert_eq!(
            value,
            json!({ "subscriptionId": SUB_A, "mode": "resourceGroups", "resourceGroups": ["rg-app"] })
        );
        let all =
            serde_json::to_value(entry(SUB_B, AzureScopeMode::All, &[])).unwrap_or(Value::Null);
        assert_eq!(
            all,
            json!({ "subscriptionId": SUB_B, "mode": "all", "resourceGroups": [] })
        );
    }

    #[test]
    fn scope_entry_rejects_unknown_modes_and_other_scope_types() {
        for raw in [
            json!({ "subscriptionId": SUB_A, "mode": "managementGroup", "resourceGroups": [] }),
            json!({ "subscriptionId": SUB_A, "mode": "ALL", "resourceGroups": [] }),
            json!({ "subscriptionId": SUB_A, "mode": "all", "resourceGroups": [], "managementGroupId": "mg" }),
            json!({ "mode": "all" }),
        ] {
            assert!(serde_json::from_value::<AzureScopeEntry>(raw).is_err());
        }
    }

    #[test]
    fn normalize_accepts_mixed_modes_and_canonicalizes_ids() {
        let result = normalize_azure_scopes(vec![
            entry(
                "00000000-0000-0000-0000-00000000000A",
                AzureScopeMode::All,
                &[],
            ),
            entry(
                SUB_B,
                AzureScopeMode::ResourceGroups,
                &[" rg-app ", "rg_data.(prod)"],
            ),
        ]);
        let scopes = result.unwrap_or_default();
        assert_eq!(scopes.len(), 2);
        assert_eq!(scopes[0].subscription_id, SUB_A);
        assert_eq!(scopes[1].resource_groups, vec!["rg-app", "rg_data.(prod)"]);
        assert_eq!(
            azure_scope_summary(&scopes),
            json!({ "subscriptions": 2, "whole_subscriptions": 1, "resource_groups": 2 })
        );
    }

    #[test]
    fn normalize_rejects_every_invalid_selection() {
        let long_name = "a".repeat(MAX_RESOURCE_GROUP_NAME_CHARS + 1);
        let many: Vec<String> = (0..=MAX_SCOPE_RESOURCE_GROUPS)
            .map(|i| format!("rg-{i}"))
            .collect();
        let many_refs: Vec<&str> = many.iter().map(String::as_str).collect();
        let cases: Vec<(Vec<AzureScopeEntry>, AzureScopeError)> = vec![
            (vec![], AzureScopeError::NoSubscription),
            (
                vec![entry("not-a-guid", AzureScopeMode::All, &[])],
                AzureScopeError::InvalidSubscriptionId,
            ),
            (
                vec![entry(
                    "--subscription-0000-0000-0000-000000000000",
                    AzureScopeMode::All,
                    &[],
                )],
                AzureScopeError::InvalidSubscriptionId,
            ),
            (
                vec![
                    entry(SUB_A, AzureScopeMode::All, &[]),
                    entry(
                        "00000000-0000-0000-0000-00000000000A",
                        AzureScopeMode::All,
                        &[],
                    ),
                ],
                AzureScopeError::DuplicateSubscription,
            ),
            (
                vec![entry(SUB_A, AzureScopeMode::All, &["rg-app"])],
                AzureScopeError::ResourceGroupsNotAllowedForAll,
            ),
            (
                vec![entry(SUB_A, AzureScopeMode::ResourceGroups, &[])],
                AzureScopeError::ResourceGroupRequired,
            ),
            (
                vec![entry(SUB_A, AzureScopeMode::ResourceGroups, &many_refs)],
                AzureScopeError::TooManyResourceGroups,
            ),
            (
                vec![entry(SUB_A, AzureScopeMode::ResourceGroups, &["rg app"])],
                AzureScopeError::InvalidResourceGroupName,
            ),
            (
                vec![entry(SUB_A, AzureScopeMode::ResourceGroups, &["rg-app."])],
                AzureScopeError::InvalidResourceGroupName,
            ),
            (
                vec![entry(SUB_A, AzureScopeMode::ResourceGroups, &["rg/app"])],
                AzureScopeError::InvalidResourceGroupName,
            ),
            (
                vec![entry(
                    SUB_A,
                    AzureScopeMode::ResourceGroups,
                    &[long_name.as_str()],
                )],
                AzureScopeError::InvalidResourceGroupName,
            ),
            (
                vec![entry(
                    SUB_A,
                    AzureScopeMode::ResourceGroups,
                    &["rg-app", "RG-APP"],
                )],
                AzureScopeError::DuplicateResourceGroup,
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(normalize_azure_scopes(input), Err(expected));
        }
        let too_many: Vec<AzureScopeEntry> = (0..=MAX_SCOPE_SUBSCRIPTIONS)
            .map(|i| {
                entry(
                    &format!("00000000-0000-0000-0000-{i:012x}"),
                    AzureScopeMode::All,
                    &[],
                )
            })
            .collect();
        assert_eq!(
            normalize_azure_scopes(too_many),
            Err(AzureScopeError::TooManySubscriptions)
        );
    }

    #[test]
    fn stored_record_is_revalidated_on_read() {
        let good = json!({ "version": 1, "scopes": [
            { "subscriptionId": SUB_A, "mode": "all", "resourceGroups": [] }
        ]});
        assert_eq!(parse_stored_azure_scopes(&good).map(|s| s.len()), Some(1));
        let tampered = json!({ "version": 1, "scopes": [
            { "subscriptionId": SUB_A, "mode": "resourceGroups", "resourceGroups": [] }
        ]});
        assert!(parse_stored_azure_scopes(&tampered).is_none());
        assert!(parse_stored_azure_scopes(&json!({ "deleted": true })).is_none());
        assert!(!is_azure_scope_disconnect_record(
            &json!({ "deleted": true })
        ));
        assert!(!is_azure_scope_disconnect_record(
            &json!({ "version": 1, "scopes": [] })
        ));
        assert!(!is_azure_scope_disconnect_record(&tampered));
    }

    #[test]
    fn disconnect_record_is_a_measured_not_connected_tombstone() {
        let record = azure_scope_disconnect_record();
        assert_eq!(
            record,
            json!({ "version": 1, "scopes": [], "disconnected": true })
        );
        assert!(is_azure_scope_disconnect_record(&record));
        // The tombstone carries no scope, so it never parses as a connected selection.
        assert!(parse_stored_azure_scopes(&record).is_none());
        let still_connected = json!({ "version": 1, "disconnected": true, "scopes": [
            { "subscriptionId": SUB_A, "mode": "all", "resourceGroups": [] }
        ]});
        assert!(!is_azure_scope_disconnect_record(&still_connected));
    }

    #[test]
    fn role_names_reduce_to_the_strongest_level_without_guessing() {
        let measured = |level, role: Option<&str>| AzureRoleLookup::Measured {
            level,
            role: role.map(str::to_string),
        };
        assert_eq!(
            classify_role_names(["Reader", "owner", "Contributor"]),
            measured(AzureScopeRoleLevel::Owner, Some("Owner"))
        );
        assert_eq!(
            classify_role_names(["Reader", "Contributor"]),
            measured(AzureScopeRoleLevel::Contributor, Some("Contributor"))
        );
        assert_eq!(
            classify_role_names(["Monitoring Reader", "Reader"]),
            measured(AzureScopeRoleLevel::Reader, Some("Monitoring Reader"))
        );
        assert_eq!(
            classify_role_names(["Reader"]),
            measured(AzureScopeRoleLevel::Reader, Some("Reader"))
        );
        assert_eq!(
            classify_role_names(["Reader", "User Access Administrator"]),
            measured(
                AzureScopeRoleLevel::Other,
                Some("User Access Administrator")
            )
        );
        assert_eq!(
            classify_role_names(["", "  ", "bad\u{0007}name"]),
            measured(AzureScopeRoleLevel::None, None)
        );
        assert_eq!(
            classify_role_names([]),
            measured(AzureScopeRoleLevel::None, None)
        );
        let long = "x".repeat(MAX_ROLE_NAME_CHARS + 20);
        match classify_role_names([long.as_str()]) {
            AzureRoleLookup::Measured { level, role } => {
                assert_eq!(level, AzureScopeRoleLevel::Other);
                assert_eq!(role.map(|r| r.chars().count()), Some(MAX_ROLE_NAME_CHARS));
            }
            AzureRoleLookup::NotMeasured(_) => panic!("a role list is always measured"),
        }
        assert_eq!(AzureScopeRoleLevel::Reader.insufficient_reason(), None);
        assert_eq!(
            AzureScopeRoleLevel::Reader.remediation_capability(),
            "read-only"
        );
        assert_eq!(
            AzureScopeRoleLevel::None.insufficient_reason(),
            Some("no_role_assignment")
        );
        for level in [
            AzureScopeRoleLevel::Reader,
            AzureScopeRoleLevel::Other,
            AzureScopeRoleLevel::Contributor,
            AzureScopeRoleLevel::Owner,
        ] {
            assert_eq!(level.insufficient_reason(), None);
        }
    }

    #[test]
    fn versioned_fdai_reader_is_a_reader_and_not_hidden_by_registry_pull() {
        use AzureScopeRoleLevel::{Other, Reader};
        let cases: [(&[&str], AzureScopeRoleLevel, &str); 9] = [
            (&["AcrPull", "FDAI Reader v1"], Reader, "FDAI Reader v1"),
            (&["FDAI Reader v1", "AcrPull"], Reader, "FDAI Reader v1"),
            (&["fdai reader V2 prod"], Reader, "fdai reader V2 prod"),
            (&["AcrPull", "Reader"], Reader, "Reader"),
            (&["AcrPull"], Other, "AcrPull"),
            (&["AcrPull", "Custom"], Other, "Custom"),
            (&["Reader and Data Access"], Other, "Reader and Data Access"),
            (&["FDAI Reader vNext"], Other, "FDAI Reader vNext"),
            // A role the Console cannot rank still outranks a reader role.
            (
                &["FDAI Reader v1", "FDAI Operator v1"],
                Other,
                "FDAI Operator v1",
            ),
        ];
        for (names, level, role) in cases {
            let role = Some(role.to_string());
            let expected = AzureRoleLookup::Measured { level, role };
            assert_eq!(classify_role_names(names.iter().copied()), expected);
        }
    }

    #[test]
    fn assignee_argument_cannot_be_read_as_a_cli_option() {
        for good in [
            "user@example.com",
            "00000000-0000-0000-0000-00000000000a",
            "user_name#EXT#@example.com",
        ] {
            assert!(is_safe_assignee(good), "{good}");
        }
        let long = "a".repeat(MAX_ASSIGNEE_CHARS + 1);
        for bad in [
            "",
            "--help",
            "-o",
            "user name@example.com",
            "user;rm@example.com",
            "a\nb",
            long.as_str(),
        ] {
            assert!(!is_safe_assignee(bad), "{bad}");
        }
    }

    #[test]
    fn subscriptions_join_measured_roles_and_block_insufficient_ones() {
        const SUB_C: &str = "00000000-0000-0000-0000-00000000000c";
        const SUB_D: &str = "00000000-0000-0000-0000-00000000000d";
        const SUB_E: &str = "00000000-0000-0000-0000-00000000000e";
        let rows = [
            json!({ "id": SUB_A, "name": "example-platform", "state": "Enabled" }),
            json!({ "id": SUB_B, "name": "example-readonly", "state": "Enabled" }),
            json!({ "id": SUB_C, "name": "example-unassigned", "state": "Enabled" }),
            json!({ "id": SUB_D, "name": "example-unmeasured", "state": "Enabled" }),
            json!({ "id": SUB_E, "name": "example-disabled", "state": "Disabled" }),
        ];
        let mut roles = BTreeMap::new();
        roles.insert(SUB_A.to_string(), classify_role_names(["Owner"]));
        roles.insert(SUB_B.to_string(), classify_role_names(["Reader"]));
        roles.insert(SUB_C.to_string(), classify_role_names([]));
        roles.insert(
            SUB_D.to_string(),
            AzureRoleLookup::NotMeasured("azure_cli_timeout"),
        );
        // A role measured for a disabled subscription must not make it selectable.
        roles.insert(SUB_E.to_string(), classify_role_names(["Owner"]));
        let subscriptions = project_subscriptions(&rows, &roles);
        assert_eq!(subscriptions.len(), 5);

        assert_eq!(subscriptions[0]["role"], json!("Owner"));
        assert_eq!(subscriptions[0]["roleLevel"], json!("owner"));
        assert_eq!(subscriptions[0]["roleStatus"], json!("measured"));
        assert_eq!(subscriptions[0]["selectable"], json!(true));
        assert_eq!(subscriptions[0]["unavailableReason"], Value::Null);

        assert_eq!(subscriptions[1]["role"], json!("Reader"));
        assert_eq!(subscriptions[1]["selectable"], json!(true));
        assert_eq!(subscriptions[1]["unavailableReason"], Value::Null);
        assert_eq!(subscriptions[1]["readOnlyObservation"], json!(true));
        assert_eq!(subscriptions[1]["remediationCapability"], json!("read-only"));

        assert_eq!(subscriptions[2]["role"], Value::Null);
        assert_eq!(subscriptions[2]["roleLevel"], json!("none"));
        assert_eq!(subscriptions[2]["roleStatus"], json!("measured"));
        assert_eq!(subscriptions[2]["selectable"], json!(false));
        assert_eq!(
            subscriptions[2]["unavailableReason"],
            json!("no_role_assignment")
        );

        // A failed lookup is reported, never turned into a role, and never blocks selection.
        assert_eq!(subscriptions[3]["role"], Value::Null);
        assert_eq!(subscriptions[3]["roleLevel"], Value::Null);
        assert_eq!(subscriptions[3]["roleStatus"], json!("not-measured"));
        assert_eq!(subscriptions[3]["roleReason"], json!("azure_cli_timeout"));
        assert_eq!(subscriptions[3]["selectable"], json!(true));

        assert_eq!(subscriptions[4]["selectable"], json!(false));
        assert_eq!(
            subscriptions[4]["unavailableReason"],
            json!("subscription_not_enabled")
        );

        assert_eq!(
            enabled_subscription_ids(&subscriptions),
            vec![
                SUB_A.to_string(),
                SUB_B.to_string(),
                SUB_C.to_string(),
                SUB_D.to_string()
            ]
        );
        assert_eq!(role_measurement_status(&subscriptions), "partial");
        assert_eq!(role_measurement_status(&subscriptions[..3]), "measured");
        assert_eq!(role_measurement_status(&subscriptions[3..]), "not-measured");
        assert_eq!(role_measurement_status(&[]), "not-measured");
    }

    #[tokio::test]
    async fn disconnect_reports_not_connected_and_never_claims_persistence_offline() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let state = AppState::from_repo_root(root, "http://127.0.0.1:59996".to_string());
        if state.db.settings_mutations_allowed() {
            // A writable database is a live venue; this unit test must not mutate it.
            return;
        }
        let response = api_settings_azure_scope_delete(State(state), HeaderMap::new()).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response
            .into_body()
            .collect()
            .await
            .map(|b| b.to_bytes())
            .unwrap_or_default();
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        assert_eq!(body["connected"], json!(false));
        assert_eq!(body["persisted"], json!(false));
        assert_eq!(body["disconnected"], json!(false));
        assert_eq!(body["source"], json!("local-validator"));
        assert_eq!(body["scopes"], json!([]));
        assert_eq!(body["execution_authority"], json!(false));
    }

    #[test]
    fn listings_project_only_well_formed_rows_and_never_invent_roles() {
        let subscriptions = project_subscriptions(
            &[
                json!({ "id": SUB_A, "name": "example-platform", "state": "Enabled" }),
                json!({ "id": SUB_B, "name": "example-sandbox", "state": "Disabled" }),
                json!({ "id": "not-a-guid", "name": "ignored", "state": "Enabled" }),
                json!({ "id": SUB_A, "name": "duplicate", "state": "Enabled" }),
            ],
            &BTreeMap::new(),
        );
        assert_eq!(subscriptions.len(), 2);
        assert_eq!(subscriptions[0]["selectable"], json!(true));
        assert_eq!(subscriptions[0]["role"], Value::Null);
        assert_eq!(subscriptions[0]["roleStatus"], json!("not-measured"));
        assert_eq!(subscriptions[1]["selectable"], json!(false));
        assert_eq!(
            subscriptions[1]["unavailableReason"],
            json!("subscription_not_enabled")
        );

        let groups = project_resource_groups(&[
            json!({ "name": "rg-app", "location": "koreacentral" }),
            json!({ "name": "RG-APP", "location": "koreacentral" }),
            json!({ "name": "bad name" }),
            json!({ "location": "koreacentral" }),
        ]);
        assert_eq!(
            groups,
            vec![json!({ "name": "rg-app", "location": "koreacentral" })]
        );
    }

    #[tokio::test]
    async fn put_rejects_invalid_scope_and_validates_without_persisting_offline() {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let state = AppState::from_repo_root(root, "http://127.0.0.1:59996".to_string());
        let writes_enabled = state.db.settings_mutations_allowed();

        let rejected = api_settings_azure_scope_put(
            State(state.clone()),
            HeaderMap::new(),
            Json(json!({ "scopes": [
                { "subscriptionId": SUB_A, "mode": "resourceGroups", "resourceGroups": [] }
            ]})),
        )
        .await;
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);

        let malformed = api_settings_azure_scope_put(
            State(state.clone()),
            HeaderMap::new(),
            Json(json!({ "scopes": [{ "subscriptionId": SUB_A, "mode": "tenant" }] })),
        )
        .await;
        assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);

        if !writes_enabled {
            let accepted = api_settings_azure_scope_put(
                State(state),
                HeaderMap::new(),
                Json(json!({ "scopes": [
                    { "subscriptionId": SUB_A, "mode": "all", "resourceGroups": [] }
                ]})),
            )
            .await;
            assert_eq!(accepted.status(), StatusCode::OK);
            let bytes = accepted
                .into_body()
                .collect()
                .await
                .map(|b| b.to_bytes())
                .unwrap_or_default();
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            assert_eq!(body["persisted"], json!(false));
            assert_eq!(body["source"], json!("local-validator"));
            assert_eq!(body["execution_authority"], json!(false));
        }
    }

    #[tokio::test]
    async fn resource_group_listing_rejects_a_non_guid_subscription_before_any_cli_call() {
        let response =
            api_settings_azure_scope_resource_groups(Query(AzureScopeResourceGroupQuery {
                subscription_id: Some("--help".to_string()),
                refresh: None,
            }))
            .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn arm_helpers_extract_jwt_oid_and_map_builtin_roles_and_rows() {
        // Payload: {"oid":"635F8861-9D50-4B05-B1F9-1AE35CF98389"}
        let fake_jwt = "eyJhbGciOiJSUzI1NiJ9.eyJvaWQiOiI2MzVGODg2MS05RDUwLTRCMDUtQjFGOS0xQUUzNUNGOTgzODkifQ.sig";
        assert_eq!(
            extract_jwt_oid(fake_jwt),
            Some(String::from("635f8861-9d50-4b05-b1f9-1ae35cf98389"))
        );
        assert_eq!(extract_jwt_oid("not-a-jwt"), None);
        assert_eq!(
            builtin_azure_role_name(
                "/subscriptions/00000000-0000-0000-0000-00000000000a/providers/Microsoft.Authorization/roleDefinitions/8e3af657-a8ff-443c-a75c-2fe8c4bcb635"
            ),
            Some("Owner")
        );
        assert_eq!(
            builtin_azure_role_name(
                "/providers/Microsoft.Authorization/roleDefinitions/acdd72a7-3385-48ef-bd42-f606fba81ae7"
            ),
            Some("Reader")
        );
        let row = normalize_arm_subscription_row(&json!({
            "subscriptionId": SUB_A,
            "displayName": "example-platform",
            "state": "Enabled"
        }))
        .expect("ARM subscription row must normalize");
        assert_eq!(row["id"], SUB_A);
        assert_eq!(row["name"], "example-platform");
        assert_eq!(row["state"], "Enabled");
    }
}
