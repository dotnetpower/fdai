//! Azure Cognitive Services / AI Foundry Model Catalog, Quota Discovery,
//! Dual-Identity Provisioning (Signed-In User vs FDAI Execution Identity),
//! and Synthetic T1 Latency/TTFT Probe.
//!
//! Safety & Constitution invariants:
//! - Zero hardcoded tenant, subscription, endpoint, or secret values.
//! - Keyless Entra tokens only (`management.azure.com` & `cognitiveservices.azure.com`).
//! - Never reports ARM HTTP 200 as operational success: waits for `provisioningState == "Succeeded"`
//!   and verifies inference readiness via an independent synthetic `"OK"` probe.
//! - Synthetic probes contain zero operator prompts, conversation history, or tool evidence.

use crate::{AzureOpenAiConfig, KeylessAzureAdapter};
use http_body_util::{BodyExt as _, Full, Limited};
use hyper::{body::Bytes, Method, Request};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const ARM_ORIGIN: &str = "https://management.azure.com";
pub const ARM_COGNITIVE_API_VERSION: &str = "2024-10-01";
pub const ARM_RESOURCE_SCOPE: &str = "https://management.azure.com";
pub const COGNITIVE_DATA_SCOPE: &str = "https://cognitiveservices.azure.com";
pub const MAX_ARM_RESPONSE_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PROBE_RESPONSE_BYTES: usize = 64 * 1024;
pub const PROBE_TIMEOUT_SECS: u64 = 10;
pub const PROBE_WINDOW_SIZE: usize = 8;
/// Default share of available model TPM quota allocated per deployment (50%).
pub const DEFAULT_TPM_ALLOCATION_PERCENT: u64 = 50;
/// Minimum remaining inference days required before a model's deprecation.inference date.
pub const MIN_INFERENCE_LEAD_DAYS: u64 = 14;

/// Explicit identity mode chosen by the operator for Azure ARM/Data-Plane operations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AzureAuthMode {
    /// Automatically prefer Workload Identity / IMDS in Azure, falling back to local `az` CLI.
    #[default]
    Auto,
    /// Explicitly use the signed-in human operator's Azure CLI / delegated token.
    SignedInUser,
    /// Explicitly use FDAI's Managed Identity / AKS Workload Identity.
    FdaiExecutionIdentity,
}

impl AzureAuthMode {
    #[must_use]
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::SignedInUser => "signed_in_user",
            Self::FdaiExecutionIdentity => "fdai_managed_identity",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "signed_in_user" | "user" | "operator" | "az_cli" => Self::SignedInUser,
            "fdai_managed_identity" | "fdai_execution_identity" | "managed_identity" | "mi" => {
                Self::FdaiExecutionIdentity
            }
            _ => Self::Auto,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CognitiveAccountInfo {
    pub id: String,
    pub name: String,
    pub resource_group: String,
    pub location: String,
    pub kind: String,
    pub endpoint: String,
    pub supports_partner_models: bool,
    pub local_auth_enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModelSkuCapacity {
    pub name: String,
    pub available_tpm: u64,
    pub default_capacity_units: u64,
    pub max_capacity_units: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClassifiedCatalogModel {
    pub publisher: String,
    pub model_format: String,
    pub family: String,
    pub version: String,
    pub lifecycle: String,
    #[serde(default)]
    pub deprecation_inference: Option<String>,
    /// `"T1"` (nano/mini/lightweight fast chat), `"T2"` (non-mini frontier/partner), `"T1-embedding"`, or `"other"`.
    pub tier: String,
    pub sub_class: String,
    pub is_partner: bool,
    pub requires_aiservices_account: bool,
    pub deployed: bool,
    pub deployments: Vec<String>,
    pub provisionable: bool,
    pub status: String,
    pub available_tpm: u64,
    pub recommended_sku: String,
    pub recommended_capacity_tpm: u64,
    pub skus: Vec<ModelSkuCapacity>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArmDeploymentSpec {
    pub deployment_name: String,
    pub publisher: String,
    pub model_format: String,
    pub family: String,
    pub version: String,
    pub sku_name: String,
    pub capacity_tpm: u64,
    pub tier: String,
    pub is_partner: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AuthPreflightInfo {
    pub auth_mode: String,
    pub resolved_via: String,
    pub subscription_id: Option<String>,
    pub subscription_name: Option<String>,
    pub principal_label: Option<String>,
    pub management_token_ok: bool,
    pub data_plane_token_ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LatencyProbeSample {
    pub timestamp_epoch_secs: u64,
    pub ok: bool,
    pub total_ms: Option<u64>,
    pub ttft_ms: Option<u64>,
    pub status_code: Option<u16>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T1CandidateLatencyView {
    pub deployment: String,
    pub family: String,
    pub publisher: String,
    pub endpoint: String,
    pub sub_class: String,
    pub status: String,
    pub total_p50_ms: Option<u64>,
    pub total_p95_ms: Option<u64>,
    pub ttft_p50_ms: Option<u64>,
    pub ttft_p95_ms: Option<u64>,
    pub samples: usize,
    pub consecutive_failures: usize,
    pub last_checked_epoch_secs: Option<u64>,
    pub last_error: Option<String>,
    pub selected: bool,
    #[serde(default)]
    pub priority_rank: Option<usize>,
    #[serde(default)]
    pub circuit_open_remaining_secs: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct T1RoutingSnapshot {
    pub schema_version: String,
    pub source: String,
    pub execution_authority: bool,
    pub probe_enabled: bool,
    pub interval_seconds: u64,
    pub updated_at_epoch_secs: u64,
    pub selection_reason: String,
    pub selected_deployment: Option<String>,
    pub selected_family: Option<String>,
    pub selected_endpoint: Option<String>,
    pub selected_p50_ms: Option<u64>,
    pub selected_ttft_p50_ms: Option<u64>,
    pub candidates: Vec<T1CandidateLatencyView>,
    #[serde(default)]
    pub profile_selections: BTreeMap<String, crate::model_routing_policy::ProfileRoutingDecision>,
    #[serde(default)]
    pub recent_transitions: Vec<crate::model_routing_policy::ModelRoutingTransitionAudit>,
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Validates an Azure ARM relative path so requests can never escape `https://management.azure.com`.
fn safe_arm_url(path_and_query: &str) -> Result<String, String> {
    let trimmed = path_and_query.trim();
    if !trimmed.starts_with('/') || trimmed.contains("..") || trimmed.contains('@') {
        return Err(String::from("ARM path must be a clean root-relative path"));
    }
    if trimmed.contains('\r') || trimmed.contains('\n') || trimmed.chars().any(char::is_whitespace) {
        return Err(String::from("ARM path contains forbidden whitespace or control characters"));
    }
    Ok(format!("{ARM_ORIGIN}{trimmed}"))
}

fn is_safe_arm_next_link(url: &str) -> bool {
    url.starts_with("https://management.azure.com/")
        && !url.contains('@')
        && !url.contains('\r')
        && !url.contains('\n')
}

/// Canonicalizes Cognitive Services model format into FDAI publisher labels.
#[must_use]
pub fn canonical_publisher_for_format(format: &str) -> String {
    match format.trim().to_ascii_lowercase().as_str() {
        "openai" => String::from("OpenAI"),
        "anthropic" => String::from("Anthropic"),
        "mistral ai" | "mistralai" | "mistral" => String::from("MistralAI"),
        "cohere" => String::from("Cohere"),
        "xai" => String::from("xAI"),
        "deepseek" => String::from("DeepSeek"),
        "meta" => String::from("Meta"),
        "microsoft" => String::from("Microsoft"),
        other if other.is_empty() => String::from("OpenAI"),
        _ => format.trim().to_string(),
    }
}

/// Maps FDAI publisher label back to the ARM `properties.model.format` value.
#[must_use]
pub fn arm_model_format_for_publisher(publisher: &str) -> String {
    match publisher.trim().to_ascii_lowercase().as_str() {
        "openai" => String::from("OpenAI"),
        "anthropic" => String::from("Anthropic"),
        "mistral" | "mistralai" | "mistral ai" => String::from("Mistral AI"),
        "cohere" => String::from("Cohere"),
        "xai" => String::from("xAI"),
        "deepseek" => String::from("DeepSeek"),
        "meta" => String::from("Meta"),
        "microsoft" => String::from("Microsoft"),
        _ => publisher.trim().to_string(),
    }
}

/// Returns `(tier, sub_class)` for a model family & capabilities.
/// - T1 fast chat: `nano` and `mini` chat models (e.g., `gpt-5.4-nano`, `gpt-4.1-nano`, `gpt-5.4-mini`, `gpt-4o-mini`).
/// - T2 frontier/partner: non-mini, non-nano high-capability chat/reasoning models (OpenAI frontier + Foundry partners).
/// - `T1-embedding`: embedding models.
/// - `other`: non-chat audio/image/video/legacy models excluded from T1/T2 chat pools.
#[must_use]
pub fn classify_model_tier(publisher: &str, family: &str, has_chat_completion: bool) -> (&'static str, &'static str) {
    let fam = family.trim().to_ascii_lowercase();
    if fam.contains("embedding") || fam.starts_with("embed-") {
        return ("T1-embedding", "embedding");
    }
    let non_chat_tokens = [
        "whisper",
        "tts",
        "dall-e",
        "gpt-image",
        "sora",
        "audio",
        "realtime",
        "transcribe",
        "moderation",
        "babbage",
        "davinci",
        "text-davinci",
        "model-router",
        "computer-use",
        "codex-mini",
    ];
    if non_chat_tokens.iter().any(|tok| fam.contains(tok)) {
        return ("other", "specialized");
    }
    if !has_chat_completion {
        return ("other", "non-chat");
    }
    let pub_lc = publisher.trim().to_ascii_lowercase();
    let is_partner = pub_lc != "openai";

    if crate::model_routing_policy::is_deep_reasoning_family(family) {
        return ("T2", "reasoning");
    }
    if fam.contains("nano") {
        return ("T1", "nano");
    }
    if fam.contains("mini")
        || fam.contains("-luna")
        || fam.contains("haiku")
        || fam.contains("flash")
        || fam.contains("-small")
        || fam.contains("ministral")
        || fam.starts_with("phi-")
        || fam.starts_with("gpt-oss-")
    {
        return ("T1", "mini");
    }

    if fam.starts_with("gpt-35") || fam.starts_with("gpt-3.5") || fam == "gpt-4" || fam == "gpt-4-32k" {
        return ("other", "legacy");
    }

    if is_partner {
        return ("T2", "partner-frontier");
    }
    ("T2", "frontier")
}

/// Generates a clean ARM-safe deployment name for a model family.
#[must_use]
pub fn default_deployment_name(tier: &str, publisher: &str, family: &str) -> String {
    let raw = if tier == "T1" {
        format!("fdai-t1-{family}")
    } else if !publisher.eq_ignore_ascii_case("openai") {
        format!("fdai-t2-{}-{}", publisher.to_ascii_lowercase(), family)
    } else {
        format!("fdai-t2-{family}")
    };
    let mut out = String::with_capacity(raw.len().min(64));
    for ch in raw.chars() {
        if out.len() >= 60 {
            break;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push('-');
        }
    }
    out.trim_matches(|c| c == '-' || c == '.').to_string()
}

fn parse_rg_from_arm_id(id: &str) -> String {
    let parts: Vec<&str> = id.split('/').filter(|s| !s.is_empty()).collect();
    parts
        .windows(2)
        .find(|w| w[0].eq_ignore_ascii_case("resourcegroups"))
        .map(|w| w[1].to_string())
        .unwrap_or_default()
}

fn version_sort_key(ver: &str) -> (u64, u64, u64, String) {
    let parts: Vec<u64> = ver
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<u64>().ok())
        .collect();
    (
        parts.first().copied().unwrap_or(0),
        parts.get(1).copied().unwrap_or(0),
        parts.get(2).copied().unwrap_or(0),
        ver.to_string(),
    )
}

fn sku_priority(sku: &str) -> u8 {
    match sku {
        "GlobalStandard" => 0,
        "DataZoneStandard" => 1,
        "Standard" => 2,
        _ => 9,
    }
}

fn normalize_usage_lookup_keys(format: &str, sku: &str, family: &str) -> Vec<String> {
    let fmt = format.trim().to_ascii_lowercase();
    let sku_lc = sku.trim().to_ascii_lowercase();
    let fam_lc = family.trim().to_ascii_lowercase();
    let mut keys = vec![
        format!("{fmt}.{sku_lc}.{fam_lc}"),
        format!("{sku_lc}.{fam_lc}"),
        format!("{fmt}.{sku_lc}.{fam_lc}").replace(' ', ""),
    ];
    if sku_lc == "globalstandard" {
        keys.push(format!("{fmt}.globalstandard.{fam_lc}"));
    }
    keys
}

fn parse_iso_date_epoch_secs(raw: &str) -> Option<u64> {
    let date_part = raw.trim().get(0..10)?;
    let bytes = date_part.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let y: i64 = date_part.get(0..4)?.parse().ok()?;
    let m: i64 = date_part.get(5..7)?.parse().ok()?;
    let d: i64 = date_part.get(8..10)?.parse().ok()?;
    if !(1970..=2999).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant civil-from-days inverse for UTC 00:00:00.
    let y_adj = y - i64::from(m <= 2);
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    if days < 0 {
        return None;
    }
    u64::try_from(days).ok()?.checked_mul(86_400)
}

/// Returns true when a model's `deprecation.inference` date has passed or falls within `min_lead_days`.
#[must_use]
pub fn is_inference_deprecated_or_expiring(
    deprecation_inference: Option<&str>,
    now_secs: u64,
    min_lead_days: u64,
) -> bool {
    let Some(raw) = deprecation_inference else {
        return false;
    };
    let Some(dep_epoch) = parse_iso_date_epoch_secs(raw) else {
        return false;
    };
    let threshold = now_secs.saturating_add(min_lead_days.saturating_mul(86_400));
    dep_epoch <= threshold
}

/// Computes the recommended deployment TPM at `DEFAULT_TPM_ALLOCATION_PERCENT` (50%) of available quota,
/// clamped to the SKU's single-deployment maximum and floored to 1,000 TPM when quota is available.
#[must_use]
pub fn compute_recommended_tpm_50pct(available_tpm: u64, sku_max_capacity_units: u64) -> u64 {
    let sku_max_tpm = if sku_max_capacity_units > 0 {
        sku_max_capacity_units.saturating_mul(1_000)
    } else {
        available_tpm
    };
    let effective = available_tpm.min(sku_max_tpm);
    if effective < 1_000 {
        return 0;
    }
    let units = effective / 1_000;
    let target_units = units
        .saturating_mul(DEFAULT_TPM_ALLOCATION_PERCENT)
        / 100;
    target_units.max(1).saturating_mul(1_000)
}

/// Classifies an ARM deployment error into `(reason_code, is_graceful_skip)`.
/// Transient/catalog/expiry/quota/support mismatches are marked skippable so batch provisioning
/// continues deploying remaining eligible lightweight models without aborting the entire run.
#[must_use]
pub fn classify_arm_provision_error(err: &str) -> (&'static str, bool) {
    let lc = err.to_ascii_lowercase();
    if lc.contains("deprecat")
        || lc.contains("retired")
        || lc.contains("end of life")
        || lc.contains("endoflife")
        || lc.contains("sunset")
        || lc.contains("expir")
        || lc.contains("http 410")
    {
        return ("skipped_deprecated", true);
    }
    if lc.contains("modelnotfound")
        || lc.contains("invalidmodel")
        || lc.contains("model not found")
        || lc.contains("does not exist")
        || lc.contains("not found")
        || lc.contains("http 404")
    {
        return ("skipped_model_unavailable", true);
    }
    if lc.contains("insufficientquota")
        || lc.contains("quotaexceeded")
        || lc.contains("insufficientcapacity")
        || lc.contains("insufficient quota")
        || lc.contains("quota")
        || lc.contains("http 429")
        || lc.contains("toomanyrequests")
    {
        return ("skipped_quota_exceeded", true);
    }
    if lc.contains("unsupported")
        || lc.contains("not supported")
        || lc.contains("skunotavailable")
        || lc.contains("invalidresourceproperties")
        || lc.contains("accountkind")
        || lc.contains("aiservices")
        || lc.contains("파트너 모델")
    {
        return ("skipped_unsupported", true);
    }
    if lc.contains("alreadyexists") || lc.contains("conflict") || lc.contains("http 409") {
        return ("skipped_already_exists", true);
    }
    ("failed", false)
}

/// Pure, offline-testable classifier combining ARM regional `models`, existing `deployments`,
/// and regional `usages` into T1 (`nano` + `mini` + lightweight OpenAI/Microsoft) and T2 entries.
#[must_use]
pub fn classify_catalog_entries(
    account_kind: &str,
    models_rows: &[Value],
    deployments_rows: &[Value],
    usages_rows: &[Value],
) -> Vec<ClassifiedCatalogModel> {
    classify_catalog_entries_at(
        account_kind,
        models_rows,
        deployments_rows,
        usages_rows,
        now_epoch_secs(),
    )
}

/// Time-parameterized variant of [`classify_catalog_entries`] for deterministic inference-expiry tests.
#[must_use]
pub fn classify_catalog_entries_at(
    account_kind: &str,
    models_rows: &[Value],
    deployments_rows: &[Value],
    usages_rows: &[Value],
    now_secs: u64,
) -> Vec<ClassifiedCatalogModel> {
    let account_supports_partners = account_kind.eq_ignore_ascii_case("AIServices");

    let mut quota_tpm: BTreeMap<String, u64> = BTreeMap::new();
    for u in usages_rows {
        let key = u
            .pointer("/name/value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if key.is_empty() || key.contains("batch") || key.contains("finetune") || key.contains("fine-tune") {
            continue;
        }
        let limit = u.get("limit").and_then(Value::as_f64).unwrap_or(0.0);
        let current = u.get("currentValue").and_then(Value::as_f64).unwrap_or(0.0);
        let avail_units = (limit - current).max(0.0).floor() as u64;
        let avail_tpm = avail_units.saturating_mul(1_000);
        quota_tpm.insert(key, avail_tpm);
    }

    let mut deployed_by_key: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for dep in deployments_rows {
        let dep_name = dep.get("name").and_then(Value::as_str).unwrap_or("").trim();
        let m_fmt = dep
            .pointer("/properties/model/format")
            .and_then(Value::as_str)
            .unwrap_or("OpenAI");
        let m_name = dep
            .pointer("/properties/model/name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if dep_name.is_empty() || m_name.is_empty() {
            continue;
        }
        let pub_name = canonical_publisher_for_format(m_fmt);
        let entry = deployed_by_key
            .entry((pub_name.to_ascii_lowercase(), m_name.to_ascii_lowercase()))
            .or_default();
        if !entry.iter().any(|existing| existing == dep_name) {
            entry.push(dep_name.to_string());
        }
    }

    let mut best_per_family: BTreeMap<(String, String), (bool, ClassifiedCatalogModel)> = BTreeMap::new();
    for row in models_rows {
        let model_obj = row.get("model").filter(|v| v.is_object()).unwrap_or(row);
        let m_format = model_obj
            .get("format")
            .and_then(Value::as_str)
            .unwrap_or("OpenAI")
            .trim();
        let family = model_obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let version = model_obj
            .get("version")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if family.is_empty() {
            continue;
        }
        let lifecycle = model_obj
            .get("lifecycleStatus")
            .and_then(Value::as_str)
            .unwrap_or("GenerallyAvailable")
            .trim();
        let lifecycle_lc = lifecycle.to_ascii_lowercase();
        if lifecycle_lc.contains("deprecated") || lifecycle_lc.contains("retired") || lifecycle_lc.contains("end") {
            continue;
        }
        let lifecycle_deprecating = lifecycle_lc.contains("deprecat");
        let deprecation_inference = model_obj
            .pointer("/deprecation/inference")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let inference_expiring = lifecycle_deprecating
            || is_inference_deprecated_or_expiring(
                deprecation_inference.as_deref(),
                now_secs,
                MIN_INFERENCE_LEAD_DAYS,
            );

        let caps = model_obj.get("capabilities").and_then(Value::as_object);
        let has_chat = caps
            .map(|c| {
                c.get("chatCompletion")
                    .and_then(Value::as_str)
                    .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                    || c.get("chatCompletion")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    || c.get("completion")
                        .and_then(Value::as_str)
                        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
                    || c.get("responses")
                        .and_then(Value::as_str)
                        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
            })
            .unwrap_or(true);

        let publisher = canonical_publisher_for_format(m_format);
        let (tier, sub_class) = classify_model_tier(&publisher, family, has_chat);
        if tier == "other" {
            continue;
        }

        let is_partner = !publisher.eq_ignore_ascii_case("openai");
        let requires_aiservices_account = is_partner;

        let mut skus: Vec<ModelSkuCapacity> = Vec::new();
        if let Some(arr) = model_obj.get("skus").and_then(Value::as_array) {
            for s in arr {
                let sku_name = s.get("name").and_then(Value::as_str).unwrap_or("").trim();
                if sku_name.is_empty() {
                    continue;
                }
                if !matches!(sku_name, "GlobalStandard" | "DataZoneStandard" | "Standard") {
                    continue;
                }
                let default_cap = s
                    .pointer("/capacity/default")
                    .and_then(Value::as_u64)
                    .unwrap_or(10);
                let max_cap = s
                    .pointer("/capacity/maximum")
                    .and_then(Value::as_u64)
                    .unwrap_or(1000);
                let rate_name = s
                    .get("usageName")
                    .and_then(Value::as_str)
                    .map(|u| u.trim().to_ascii_lowercase())
                    .filter(|u| !u.is_empty());
                let avail_tpm = if let Some(rn) = rate_name {
                    quota_tpm.get(&rn).copied().unwrap_or(0)
                } else {
                    normalize_usage_lookup_keys(m_format, sku_name, family)
                        .iter()
                        .find_map(|k| quota_tpm.get(k).copied())
                        .unwrap_or_else(|| {
                            if is_partner {
                                default_cap.saturating_mul(1_000)
                            } else {
                                0
                            }
                        })
                };
                skus.push(ModelSkuCapacity {
                    name: sku_name.to_string(),
                    available_tpm: avail_tpm,
                    default_capacity_units: default_cap,
                    max_capacity_units: max_cap,
                });
            }
        }
        skus.sort_by(|a, b| {
            b.available_tpm
                .cmp(&a.available_tpm)
                .then_with(|| sku_priority(&a.name).cmp(&sku_priority(&b.name)))
        });

        let best_sku = skus
            .iter()
            .find(|s| s.available_tpm >= 1_000)
            .or_else(|| skus.first());
        let available_tpm = best_sku.map(|s| s.available_tpm).unwrap_or(0);
        let recommended_sku = best_sku
            .map(|s| s.name.clone())
            .unwrap_or_else(|| String::from("GlobalStandard"));
        let best_sku_max_units = best_sku.map(|s| s.max_capacity_units).unwrap_or(0);
        let recommended_capacity_tpm = if inference_expiring {
            0
        } else {
            compute_recommended_tpm_50pct(available_tpm, best_sku_max_units)
        };

        let key = (publisher.to_ascii_lowercase(), family.to_ascii_lowercase());
        let deployments = deployed_by_key.get(&key).cloned().unwrap_or_default();
        let deployed = !deployments.is_empty();
        let account_compatible = !requires_aiservices_account || account_supports_partners;
        let provisionable =
            !deployed && !inference_expiring && account_compatible && available_tpm >= 1_000;
        let status = if deployed {
            "deployed"
        } else if inference_expiring {
            "inference-expiring"
        } else if !account_compatible {
            "account-kind-mismatch"
        } else if available_tpm >= 1_000 {
            "provisionable"
        } else {
            "quota-unavailable"
        };

        let candidate = ClassifiedCatalogModel {
            publisher,
            model_format: m_format.to_string(),
            family: family.to_string(),
            version: version.to_string(),
            lifecycle: lifecycle.to_string(),
            deprecation_inference,
            tier: tier.to_string(),
            sub_class: sub_class.to_string(),
            is_partner,
            requires_aiservices_account,
            deployed,
            deployments,
            provisionable,
            status: status.to_string(),
            available_tpm,
            recommended_sku,
            recommended_capacity_tpm,
            skus,
        };

        let is_default_version = model_obj
            .get("isDefaultVersion")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let replace = match best_per_family.get(&key) {
            None => true,
            Some((prev_def, prev)) => {
                (
                    candidate.deployed,
                    candidate.provisionable,
                    is_default_version,
                    version_sort_key(&candidate.version),
                ) > (
                    prev.deployed,
                    prev.provisionable,
                    *prev_def,
                    version_sort_key(&prev.version),
                )
            }
        };
        if replace {
            best_per_family.insert(key, (is_default_version, candidate));
        }
    }

    let mut out: Vec<ClassifiedCatalogModel> = best_per_family
        .into_values()
        .map(|(_, m)| m)
        .collect();
    out.sort_by(|a, b| {
        let tier_rank = |t: &str| match t {
            "T1" => 0,
            "T2" => 1,
            "T1-embedding" => 2,
            _ => 3,
        };
        tier_rank(&a.tier)
            .cmp(&tier_rank(&b.tier))
            .then_with(|| b.deployed.cmp(&a.deployed))
            .then_with(|| b.provisionable.cmp(&a.provisionable))
            .then_with(|| a.publisher.cmp(&b.publisher))
            .then_with(|| a.family.cmp(&b.family))
    });
    out
}

/// Builds a batch provisioning plan:
/// - `tier_scope = "t1_all"`: ALL provisionable T1 (`nano` + `mini`) chat models.
/// - `tier_scope = "t2_all"`: ALL provisionable T2 non-mini frontier + partner models.
/// - `tier_scope = "both"`: ALL provisionable T1 (`nano` + `mini`) + T2 frontier & partner models.
#[must_use]
pub fn build_batch_provision_plan(
    catalog: &[ClassifiedCatalogModel],
    tier_scope: &str,
    include_partners: bool,
    selected_families: Option<&[String]>,
) -> Vec<ArmDeploymentSpec> {
    let scope_lc = tier_scope.trim().to_ascii_lowercase();
    let allow_t1 = matches!(scope_lc.as_str(), "t1" | "t1_all" | "both" | "all");
    let allow_t2 = matches!(scope_lc.as_str(), "t2" | "t2_all" | "both" | "all");
    let explicit_set: Option<BTreeSet<String>> = selected_families.map(|list| {
        list.iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    });

    let mut specs = Vec::new();
    for m in catalog {
        if !m.provisionable {
            continue;
        }
        if m.tier == "T1" && !allow_t1 {
            continue;
        }
        if m.tier == "T2" && !allow_t2 {
            continue;
        }
        if !matches!(m.tier.as_str(), "T1" | "T2") {
            continue;
        }
        if m.is_partner && !include_partners {
            continue;
        }
        if let Some(ref set) = explicit_set {
            let fam_key = m.family.to_ascii_lowercase();
            let full_key = format!("{}:{}", m.publisher.to_ascii_lowercase(), fam_key);
            if !set.contains(&fam_key) && !set.contains(&full_key) {
                continue;
            }
        }
        let cap_tpm = m.recommended_capacity_tpm.max(1_000);
        specs.push(ArmDeploymentSpec {
            deployment_name: default_deployment_name(&m.tier, &m.publisher, &m.family),
            publisher: m.publisher.clone(),
            model_format: m.model_format.clone(),
            family: m.family.clone(),
            version: m.version.clone(),
            sku_name: m.recommended_sku.clone(),
            capacity_tpm: cap_tpm,
            tier: m.tier.clone(),
            is_partner: m.is_partner,
        });
    }
    specs
}

fn percentile_u64(sorted: &[u64], pct: f64) -> Option<u64> {
    if sorted.is_empty() {
        return None;
    }
    let idx = ((sorted.len().saturating_sub(1)) as f64 * pct).round() as usize;
    sorted.get(idx.min(sorted.len() - 1)).copied()
}

/// Pure deterministic T1 latency routing calculator (matches `narrator-routing-and-latency-ko.md`).
/// - Keeps only samples within `2 * interval_seconds` (sliding window up to 8).
/// - Excludes candidates whose most recent probe failed until a subsequent probe succeeds.
/// - Picks the healthy candidate with the lowest `total_p50_ms` (tie-broken by `ttft_p50_ms`).
#[must_use]
pub fn compute_t1_routing_snapshot(
    probe_enabled: bool,
    interval_seconds: u64,
    now_secs: u64,
    candidates_meta: &[(String, String, String, String, String)],
    history_by_dep: &BTreeMap<String, Vec<LatencyProbeSample>>,
) -> T1RoutingSnapshot {
    let max_age = interval_seconds.saturating_mul(2).max(60);
    let mut views: Vec<T1CandidateLatencyView> = Vec::with_capacity(candidates_meta.len());

    for (dep, fam, pub_name, ep, sub_class) in candidates_meta {
        let hist = history_by_dep.get(dep).map(Vec::as_slice).unwrap_or(&[]);
        let last_sample = hist.last();
        let last_checked = last_sample.map(|s| s.timestamp_epoch_secs);
        let consecutive_failures = hist.iter().rev().take_while(|s| !s.ok).count();
        let last_error = last_sample.and_then(|s| s.error.clone());

        let mut fresh_totals: Vec<u64> = Vec::new();
        let mut fresh_ttfts: Vec<u64> = Vec::new();
        for s in hist.iter().rev().take(PROBE_WINDOW_SIZE) {
            if now_secs.saturating_sub(s.timestamp_epoch_secs) > max_age {
                continue;
            }
            if s.ok {
                if let Some(tot) = s.total_ms {
                    fresh_totals.push(tot);
                }
                if let Some(ttft) = s.ttft_ms {
                    fresh_ttfts.push(ttft);
                }
            }
        }
        fresh_totals.sort_unstable();
        fresh_ttfts.sort_unstable();

        let status = if consecutive_failures > 0 {
            "unhealthy"
        } else if !fresh_totals.is_empty() {
            "measured"
        } else if hist.iter().any(|s| s.ok) {
            "stale"
        } else {
            "unmeasured"
        };

        views.push(T1CandidateLatencyView {
            deployment: dep.clone(),
            family: fam.clone(),
            publisher: pub_name.clone(),
            endpoint: ep.clone(),
            sub_class: sub_class.clone(),
            status: status.to_string(),
            total_p50_ms: percentile_u64(&fresh_totals, 0.50),
            total_p95_ms: percentile_u64(&fresh_totals, 0.95),
            ttft_p50_ms: percentile_u64(&fresh_ttfts, 0.50),
            ttft_p95_ms: percentile_u64(&fresh_ttfts, 0.95),
            samples: fresh_totals.len(),
            consecutive_failures,
            last_checked_epoch_secs: last_checked,
            last_error,
            selected: false,
            priority_rank: None,
            circuit_open_remaining_secs: 0,
        });
    }

    views.sort_by(|a, b| {
        let rank = |st: &str| match st {
            "measured" => 0,
            "stale" => 1,
            "unmeasured" => 2,
            _ => 3,
        };
        rank(&a.status)
            .cmp(&rank(&b.status))
            .then_with(|| a.total_p50_ms.unwrap_or(u64::MAX).cmp(&b.total_p50_ms.unwrap_or(u64::MAX)))
            .then_with(|| a.ttft_p50_ms.unwrap_or(u64::MAX).cmp(&b.ttft_p50_ms.unwrap_or(u64::MAX)))
            .then_with(|| a.deployment.cmp(&b.deployment))
    });

    let mut selected_deployment = None;
    let mut selected_family = None;
    let mut selected_endpoint = None;
    let mut selected_p50_ms = None;
    let mut selected_ttft_p50_ms = None;
    let mut selection_reason = if !probe_enabled {
        String::from("disabled")
    } else {
        String::from("unavailable")
    };

    if let Some(best) = views.iter_mut().find(|v| v.status != "unhealthy") {
        best.selected = true;
        selected_deployment = Some(best.deployment.clone());
        selected_family = Some(best.family.clone());
        selected_endpoint = Some(best.endpoint.clone());
        selected_p50_ms = best.total_p50_ms;
        selected_ttft_p50_ms = best.ttft_p50_ms;
        selection_reason = if best.status == "measured" {
            String::from("latency")
        } else if !probe_enabled {
            String::from("disabled")
        } else {
            best.status.clone()
        };
    }

    T1RoutingSnapshot {
        schema_version: String::from("1.0.0"),
        source: String::from("core-t1-mini-routing"),
        execution_authority: false,
        probe_enabled,
        interval_seconds,
        updated_at_epoch_secs: now_secs,
        selection_reason,
        selected_deployment,
        selected_family,
        selected_endpoint,
        selected_p50_ms,
        selected_ttft_p50_ms,
        candidates: views,
        profile_selections: BTreeMap::new(),
        recent_transitions: Vec::new(),
    }
}

/// Computes a single-chain T1 priority routing snapshot over actually deployed T1 candidates,
/// honoring operator `custom_priority_order` and `max_total_p50_ms` SLO failover + hysteresis.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn compute_t1_routing_snapshot_with_t1_policy(
    probe_enabled: bool,
    interval_seconds: u64,
    now_secs: u64,
    candidates_meta: &[(String, String, String, String, String)],
    history_by_dep: &BTreeMap<String, Vec<LatencyProbeSample>>,
    passive_circuits: &BTreeMap<String, crate::model_routing_policy::PassiveCircuitState>,
    previous_decision: Option<&crate::model_routing_policy::ProfileRoutingDecision>,
    custom_priority_order: &[String],
    max_total_p50_ms: u64,
) -> T1RoutingSnapshot {
    let mut snap = compute_t1_routing_snapshot(
        probe_enabled,
        interval_seconds,
        now_secs,
        candidates_meta,
        history_by_dep,
    );
    let max_passive_age = interval_seconds.saturating_mul(2).max(120);
    let telemetry: Vec<crate::model_routing_policy::CandidateTelemetry> = snap
        .candidates
        .iter()
        .map(|v| {
            let p_state = passive_circuits.get(&v.deployment.to_ascii_lowercase());
            let passive_fresh = p_state.is_some_and(|p| {
                now_secs.saturating_sub(p.last_updated_epoch) <= max_passive_age
            });
            let passive_lat = if passive_fresh {
                p_state.and_then(crate::model_routing_policy::median_passive_latency_ms)
            } else {
                None
            };
            let hist = history_by_dep.get(&v.deployment).map(Vec::as_slice).unwrap_or(&[]);
            let probe_consec_succ = hist.iter().rev().take_while(|s| s.ok).count() as u64;
            let passive_consec_succ = if passive_fresh {
                p_state.map(|p| p.consecutive_successes).unwrap_or(0)
            } else {
                0
            };
            let passive_fails = if passive_fresh {
                p_state.map(|p| p.consecutive_failures).unwrap_or(0)
            } else {
                0
            };
            let open_until = p_state.map(|p| p.circuit_open_until_epoch).unwrap_or(0);
            let last_status = p_state
                .and_then(|p| p.last_status_code)
                .or_else(|| hist.last().and_then(|s| s.status_code));
            crate::model_routing_policy::CandidateTelemetry {
                deployment: v.deployment.clone(),
                family: v.family.clone(),
                publisher: v.publisher.clone(),
                endpoint: v.endpoint.clone(),
                ttft_p50_ms: v.ttft_p50_ms,
                total_p50_ms: passive_lat.or(v.total_p50_ms),
                consecutive_failures: (v.consecutive_failures as u64).max(passive_fails),
                consecutive_successes: probe_consec_succ.max(passive_consec_succ),
                circuit_open_until_epoch: open_until,
                last_status_code: last_status,
            }
        })
        .collect();

    let (decision, ordered_deps) = crate::model_routing_policy::select_t1_priority_deployment(
        &telemetry,
        custom_priority_order,
        max_total_p50_ms,
        previous_decision,
        now_secs,
    );

    let rank_map: BTreeMap<String, usize> = ordered_deps
        .iter()
        .enumerate()
        .map(|(i, d)| (d.to_ascii_lowercase(), i + 1))
        .collect();

    for v in &mut snap.candidates {
        let key = v.deployment.to_ascii_lowercase();
        v.priority_rank = rank_map.get(&key).copied();
        let rem = passive_circuits
            .get(&key)
            .map(|p| p.circuit_open_until_epoch.saturating_sub(now_secs))
            .unwrap_or(0);
        v.circuit_open_remaining_secs = rem;
        v.selected = decision
            .selected_deployment
            .as_deref()
            .is_some_and(|sel| sel.eq_ignore_ascii_case(&v.deployment));
    }
    snap.candidates.sort_by_key(|v| {
        (
            v.priority_rank.unwrap_or(usize::MAX),
            v.deployment.clone(),
        )
    });

    if let Some(ref dep) = decision.selected_deployment {
        snap.selected_deployment = Some(dep.clone());
        snap.selected_family = decision.selected_family.clone();
        snap.selected_endpoint = decision.selected_endpoint.clone();
        snap.selected_p50_ms = decision.p50_ms;
        snap.selected_ttft_p50_ms = decision.ttft_p50_ms;
        snap.selection_reason = format!("policy:{}", decision.reason);
    } else if decision.reason == "all_candidates_unavailable" {
        snap.selected_deployment = None;
        snap.selected_family = None;
        snap.selected_endpoint = None;
        snap.selected_p50_ms = None;
        snap.selected_ttft_p50_ms = None;
        snap.selection_reason = String::from("policy:all_candidates_unavailable");
    }

    if decision.switched {
        snap.recent_transitions.push(
            crate::model_routing_policy::ModelRoutingTransitionAudit {
                timestamp_epoch_secs: now_secs,
                profile: String::from("t1.standard"),
                from_deployment: decision.previous_deployment.clone(),
                to_deployment: decision.selected_deployment.clone(),
                to_family: decision.selected_family.clone(),
                reason: decision.reason.clone(),
                p50_ms: decision.p50_ms,
                ttft_p50_ms: decision.ttft_p50_ms,
            },
        );
    }
    snap.profile_selections
        .insert(String::from("t1.standard"), decision);
    snap
}

impl KeylessAzureAdapter {
    /// Checks available Azure credentials for the chosen `AzureAuthMode` without exposing any secret/token.
    pub async fn preflight_auth(
        &self,
        mode: AzureAuthMode,
        delegated_arm_bearer: Option<&str>,
    ) -> AuthPreflightInfo {
        let mut sub_id = std::env::var("AZURE_SUBSCRIPTION_ID")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let mut sub_name = None;
        let mut principal_label = None;

        if matches!(mode, AzureAuthMode::SignedInUser | AzureAuthMode::Auto) {
            if let Ok(out) = tokio::time::timeout(
                Duration::from_secs(8),
                tokio::process::Command::new("az")
                    .args(["account", "show", "--output", "json"])
                    .output(),
            )
            .await
            {
                if let Ok(o) = out {
                    if o.status.success() {
                        if let Ok(v) = serde_json::from_slice::<Value>(&o.stdout) {
                            if sub_id.is_none() {
                                sub_id = v.get("id").and_then(Value::as_str).map(String::from);
                            }
                            sub_name = v.get("name").and_then(Value::as_str).map(String::from);
                            principal_label = v
                                .pointer("/user/name")
                                .and_then(Value::as_str)
                                .map(String::from);
                        }
                    }
                }
            }
        }

        let mgmt_res = self
            .acquire_bearer_token_for_mode(ARM_RESOURCE_SCOPE, mode, delegated_arm_bearer, None)
            .await;
        let data_res = self
            .acquire_bearer_token_for_mode(COGNITIVE_DATA_SCOPE, mode, None, None)
            .await;

        let (management_token_ok, resolved_via, detail) = match mgmt_res {
            Ok((_tok, via)) => (
                true,
                via,
                String::from("Azure Management API 인증 토큰이 확인되었습니다."),
            ),
            Err(err) => (
                false,
                String::from("unavailable"),
                format!("Azure Management API 인증 실패: {err}"),
            ),
        };

        AuthPreflightInfo {
            auth_mode: mode.as_str().to_string(),
            resolved_via,
            subscription_id: sub_id,
            subscription_name: sub_name,
            principal_label,
            management_token_ok,
            data_plane_token_ok: data_res.is_ok(),
            detail,
        }
    }

    async fn arm_get_paginated(
        &self,
        initial_path: &str,
        bearer: &str,
        max_pages: usize,
    ) -> Result<Vec<Value>, String> {
        let mut url = safe_arm_url(initial_path)?;
        let mut rows: Vec<Value> = Vec::new();
        let mut seen_urls: BTreeSet<String> = BTreeSet::new();
        for _ in 0..max_pages.clamp(1, 20) {
            if !seen_urls.insert(url.clone()) {
                break;
            }
            let req = Request::builder()
                .method(Method::GET)
                .uri(&url)
                .header("Authorization", format!("Bearer {bearer}"))
                .header("Accept", "application/json")
                .body(Full::new(Bytes::new()))
                .map_err(|e| e.to_string())?;
            let resp = tokio::time::timeout(Duration::from_secs(20), self.http_client.request(req))
                .await
                .map_err(|_| String::from("Azure ARM request timed out"))?
                .map_err(|e| format!("Azure ARM HTTP error: {e}"))?;
            let status = resp.status();
            let body = Limited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES)
                .collect()
                .await
                .map_err(|_| String::from("Azure ARM response exceeded 4 MiB cap"))?
                .to_bytes();
            if !status.is_success() {
                let preview: String = String::from_utf8_lossy(&body).chars().take(200).collect();
                return Err(format!("Azure ARM HTTP {}: {preview}", status.as_u16()));
            }
            let parsed: Value = serde_json::from_slice(&body)
                .map_err(|e| format!("Azure ARM invalid JSON: {e}"))?;
            if let Some(arr) = parsed.get("value").and_then(Value::as_array) {
                rows.extend(arr.iter().cloned());
            }
            match parsed.get("nextLink").and_then(Value::as_str) {
                Some(next) if is_safe_arm_next_link(next) => {
                    url = next.to_string();
                }
                _ => break,
            }
        }
        Ok(rows)
    }

    /// Lists Azure OpenAI (`OpenAI`) and Azure AI Foundry (`AIServices`) accounts in the subscription.
    pub async fn discover_cognitive_accounts(
        &self,
        subscription_id: &str,
        mode: AzureAuthMode,
        delegated_arm_bearer: Option<&str>,
    ) -> Result<Vec<CognitiveAccountInfo>, String> {
        let sub = subscription_id.trim();
        if sub.is_empty() || !sub.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(String::from("Invalid Azure subscription_id"));
        }
        let (bearer, _via) = self
            .acquire_bearer_token_for_mode(ARM_RESOURCE_SCOPE, mode, delegated_arm_bearer, None)
            .await?;
        let path = format!(
            "/subscriptions/{sub}/providers/Microsoft.CognitiveServices/accounts?api-version={ARM_COGNITIVE_API_VERSION}"
        );
        let rows = self.arm_get_paginated(&path, &bearer, 5).await?;
        let mut out = Vec::new();
        for r in rows {
            let kind = r.get("kind").and_then(Value::as_str).unwrap_or("").trim();
            if !kind.eq_ignore_ascii_case("OpenAI") && !kind.eq_ignore_ascii_case("AIServices") {
                continue;
            }
            let id = r.get("id").and_then(Value::as_str).unwrap_or("").to_string();
            let name = r.get("name").and_then(Value::as_str).unwrap_or("").to_string();
            let location = r
                .get("location")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let endpoint = r
                .pointer("/properties/endpoint")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim_end_matches('/')
                .to_string();
            let local_auth_enabled = !r
                .pointer("/properties/disableLocalAuth")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let resource_group = parse_rg_from_arm_id(&id);
            if name.is_empty() || resource_group.is_empty() || location.is_empty() {
                continue;
            }
            out.push(CognitiveAccountInfo {
                id,
                name,
                resource_group,
                location,
                kind: kind.to_string(),
                endpoint,
                supports_partner_models: kind.eq_ignore_ascii_case("AIServices"),
                local_auth_enabled,
            });
        }
        out.sort_by(|a, b| {
            b.supports_partner_models
                .cmp(&a.supports_partner_models)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(out)
    }

    /// Queries live regional models, existing account deployments, and regional quota usages concurrently.
    pub async fn discover_model_catalog(
        &self,
        subscription_id: &str,
        account: &CognitiveAccountInfo,
        mode: AzureAuthMode,
        delegated_arm_bearer: Option<&str>,
    ) -> Result<Vec<ClassifiedCatalogModel>, String> {
        let sub = subscription_id.trim();
        let (bearer, _via) = self
            .acquire_bearer_token_for_mode(ARM_RESOURCE_SCOPE, mode, delegated_arm_bearer, None)
            .await?;
        let models_path = format!(
            "/subscriptions/{sub}/providers/Microsoft.CognitiveServices/locations/{}/models?api-version={ARM_COGNITIVE_API_VERSION}",
            account.location
        );
        let deps_path = format!(
            "/subscriptions/{sub}/resourceGroups/{}/providers/Microsoft.CognitiveServices/accounts/{}/deployments?api-version={ARM_COGNITIVE_API_VERSION}",
            account.resource_group, account.name
        );
        let usages_path = format!(
            "/subscriptions/{sub}/providers/Microsoft.CognitiveServices/locations/{}/usages?api-version={ARM_COGNITIVE_API_VERSION}",
            account.location
        );
        let (models_res, deps_res, usages_res) = tokio::join!(
            self.arm_get_paginated(&models_path, &bearer, 16),
            self.arm_get_paginated(&deps_path, &bearer, 8),
            self.arm_get_paginated(&usages_path, &bearer, 16),
        );
        let models_rows = models_res?;
        let deps_rows = deps_res?;
        let usages_rows = usages_res.unwrap_or_default();
        Ok(classify_catalog_entries(
            &account.kind,
            &models_rows,
            &deps_rows,
            &usages_rows,
        ))
    }

    /// Creates or updates one Azure Cognitive Services / Foundry model deployment via ARM PUT
    /// and polls `provisioningState` until `Succeeded` (never treating HTTP 200/201 alone as done).
    pub async fn create_and_wait_deployment(
        &self,
        subscription_id: &str,
        account: &CognitiveAccountInfo,
        spec: &ArmDeploymentSpec,
        mode: AzureAuthMode,
        delegated_arm_bearer: Option<&str>,
    ) -> Result<Value, String> {
        let sub = subscription_id.trim();
        if spec.is_partner && !account.supports_partner_models {
            return Err(format!(
                "파트너 모델({} {})은 Azure AI Foundry(AIServices) 계정이 필요합니다 (현재 계정 종류: {}).",
                spec.publisher, spec.family, account.kind
            ));
        }
        let (bearer, _via) = self
            .acquire_bearer_token_for_mode(ARM_RESOURCE_SCOPE, mode, delegated_arm_bearer, None)
            .await?;
        let path = format!(
            "/subscriptions/{sub}/resourceGroups/{}/providers/Microsoft.CognitiveServices/accounts/{}/deployments/{}?api-version={ARM_COGNITIVE_API_VERSION}",
            account.resource_group, account.name, spec.deployment_name
        );
        let url = safe_arm_url(&path)?;
        let cap_units = (spec.capacity_tpm / 1_000).max(1);
        let mut model_obj = json!({
            "format": spec.model_format,
            "name": spec.family,
        });
        if !spec.version.trim().is_empty() {
            if let Some(m) = model_obj.as_object_mut() {
                m.insert(String::from("version"), json!(spec.version.trim()));
            }
        }
        let body_json = json!({
            "sku": {
                "name": spec.sku_name,
                "capacity": cap_units
            },
            "properties": {
                "model": model_obj,
                "versionUpgradeOption": "OnceNewDefaultVersionAvailable"
            }
        });

        let req = Request::builder()
            .method(Method::PUT)
            .uri(&url)
            .header("Authorization", format!("Bearer {bearer}"))
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(body_json.to_string())))
            .map_err(|e| e.to_string())?;
        let resp = tokio::time::timeout(Duration::from_secs(30), self.http_client.request(req))
            .await
            .map_err(|_| String::from("ARM deployment PUT timed out"))?
            .map_err(|e| format!("ARM deployment PUT HTTP error: {e}"))?;
        let status = resp.status();
        let bytes = Limited::new(resp.into_body(), MAX_ARM_RESPONSE_BYTES)
            .collect()
            .await
            .map_err(|_| String::from("ARM deployment PUT response exceeded cap"))?
            .to_bytes();
        if !status.is_success() {
            let preview: String = String::from_utf8_lossy(&bytes).chars().take(260).collect();
            return Err(format!("ARM deployment creation rejected (HTTP {}): {preview}", status.as_u16()));
        }

        for attempt in 0..24_u32 {
            let get_req = Request::builder()
                .method(Method::GET)
                .uri(&url)
                .header("Authorization", format!("Bearer {bearer}"))
                .header("Accept", "application/json")
                .body(Full::new(Bytes::new()))
                .map_err(|e| e.to_string())?;
            let get_resp = tokio::time::timeout(
                Duration::from_secs(15),
                self.http_client.request(get_req),
            )
            .await
            .map_err(|_| String::from("ARM deployment status poll timed out"))?
            .map_err(|e| format!("ARM deployment poll error: {e}"))?;
            let get_bytes = Limited::new(get_resp.into_body(), MAX_ARM_RESPONSE_BYTES)
                .collect()
                .await
                .map_err(|_| String::from("ARM deployment poll response exceeded cap"))?
                .to_bytes();
            if let Ok(val) = serde_json::from_slice::<Value>(&get_bytes) {
                let prov_state = val
                    .pointer("/properties/provisioningState")
                    .and_then(Value::as_str)
                    .unwrap_or("Unknown");
                if prov_state.eq_ignore_ascii_case("Succeeded") {
                    return Ok(val);
                }
                if prov_state.eq_ignore_ascii_case("Failed")
                    || prov_state.eq_ignore_ascii_case("Canceled")
                {
                    return Err(format!(
                        "ARM 배포 상태 실패({prov_state}): {}",
                        spec.deployment_name
                    ));
                }
            }
            if attempt < 23 {
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
        Err(format!(
            "ARM 배포 완료 대기 시간 초과: {}",
            spec.deployment_name
        ))
    }

    /// Runs a fixed synthetic streaming `"OK"` latency probe measuring TTFT and total duration.
    /// Carries zero operator prompts, conversation history, or tool data.
    pub async fn probe_deployment_latency(
        &self,
        cfg: &AzureOpenAiConfig,
        mode: AzureAuthMode,
    ) -> LatencyProbeSample {
        let ts = now_epoch_secs();
        let ep = cfg.endpoint.trim_end_matches('/');
        let ep_safe = ep.starts_with("https://")
            || ep.starts_with("http://127.0.0.1")
            || ep.starts_with("http://[::1]");
        if !ep_safe {
            return LatencyProbeSample {
                timestamp_epoch_secs: ts,
                ok: false,
                total_ms: None,
                ttft_ms: None,
                status_code: None,
                error: Some(String::from("invalid_endpoint_scheme")),
            };
        }
        let bearer = match self
            .acquire_bearer_token_for_mode(
                COGNITIVE_DATA_SCOPE,
                mode,
                None,
                cfg.token_endpoint_override.as_deref(),
            )
            .await
        {
            Ok((tok, _)) => tok,
            Err(err) => {
                return LatencyProbeSample {
                    timestamp_epoch_secs: ts,
                    ok: false,
                    total_ms: None,
                    ttft_ms: None,
                    status_code: None,
                    error: Some(format!("auth_error: {err}")),
                };
            }
        };
        let mut probe_lease = match crate::llm_governor::admit_adapter_call(
            "fdai-t1-latency-probe",
            format!("probe:{}:{}", cfg.deployment, ts / 60),
            fdai_domain_core::llm_guardrails::LlmWorkloadProfile::BackgroundProbe,
            &cfg.deployment,
            64,
            256,
        )
        .await
        {
            Ok(l) => l,
            Err(err) => {
                return LatencyProbeSample {
                    timestamp_epoch_secs: ts,
                    ok: false,
                    total_ms: None,
                    ttft_ms: None,
                    status_code: Some(429),
                    error: Some(err),
                };
            }
        };
        let url = format!(
            "{ep}/openai/deployments/{}/chat/completions?api-version={}",
            cfg.deployment, cfg.api_version
        );
        let dep_lc = cfg.deployment.to_ascii_lowercase();
        let is_reasoning_or_gpt5 = dep_lc.contains("gpt-5")
            || dep_lc.contains("gpt-6")
            || dep_lc.contains("gpt-oss")
            || dep_lc.contains("o1")
            || dep_lc.contains("o3")
            || dep_lc.contains("o4");
        let is_gpt5_base_reasoning = (dep_lc.contains("gpt-5-nano") || dep_lc.contains("gpt-5-mini"))
            && !dep_lc.contains("5.4")
            && !dep_lc.contains("5.6");
        let payload = if is_gpt5_base_reasoning {
            json!({
                "messages": [
                    {"role": "system", "content": "Reply with exactly OK."},
                    {"role": "user", "content": "OK"}
                ],
                "stream": true,
                "reasoning_effort": "minimal",
                "max_completion_tokens": 256
            })
        } else if is_reasoning_or_gpt5 {
            json!({
                "messages": [
                    {"role": "system", "content": "Reply with exactly OK."},
                    {"role": "user", "content": "OK"}
                ],
                "stream": true,
                "max_completion_tokens": 256
            })
        } else {
            json!({
                "messages": [
                    {"role": "system", "content": "Reply with exactly OK."},
                    {"role": "user", "content": "OK"}
                ],
                "stream": true,
                "max_tokens": 32,
                "temperature": 0.0
            })
        };

        let req = match Request::builder()
            .method(Method::POST)
            .uri(&url)
            .header("Authorization", format!("Bearer {bearer}"))
            .header("Content-Type", "application/json")
            .body(Full::new(Bytes::from(payload.to_string())))
        {
            Ok(r) => r,
            Err(e) => {
                return LatencyProbeSample {
                    timestamp_epoch_secs: ts,
                    ok: false,
                    total_ms: None,
                    ttft_ms: None,
                    status_code: None,
                    error: Some(e.to_string()),
                };
            }
        };

        probe_lease.mark_dispatched();
        let started = Instant::now();
        let resp = match tokio::time::timeout(
            Duration::from_secs(PROBE_TIMEOUT_SECS),
            self.http_client.request(req),
        )
        .await
        {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                return LatencyProbeSample {
                    timestamp_epoch_secs: ts,
                    ok: false,
                    total_ms: None,
                    ttft_ms: None,
                    status_code: None,
                    error: Some(format!("transport_error: {e}")),
                };
            }
            Err(_) => {
                return LatencyProbeSample {
                    timestamp_epoch_secs: ts,
                    ok: false,
                    total_ms: None,
                    ttft_ms: None,
                    status_code: None,
                    error: Some(String::from("probe_timeout")),
                };
            }
        };

        let status = resp.status();
        if !status.is_success() {
            return LatencyProbeSample {
                timestamp_epoch_secs: ts,
                ok: false,
                total_ms: None,
                ttft_ms: None,
                status_code: Some(status.as_u16()),
                error: Some(format!("http_{}", status.as_u16())),
            };
        }

        let mut body = resp.into_body();
        let mut ttft_ms: Option<u64> = None;
        let mut total_bytes: usize = 0;
        let mut collected = String::new();
        let mut line_buf = String::new();

        let stream_result = tokio::time::timeout(Duration::from_secs(PROBE_TIMEOUT_SECS), async {
            while let Some(frame_res) = body.frame().await {
                let frame = frame_res.map_err(|e| format!("stream_error: {e}"))?;
                if let Some(chunk) = frame.data_ref() {
                    total_bytes = total_bytes.saturating_add(chunk.len());
                    if total_bytes > MAX_PROBE_RESPONSE_BYTES {
                        return Err(String::from("probe_response_cap_exceeded"));
                    }
                    line_buf.push_str(&String::from_utf8_lossy(chunk));
                    while let Some(nl) = line_buf.find('\n') {
                        let line = line_buf[..nl].trim().to_string();
                        line_buf.drain(..=nl);
                        if let Some(data) = line.strip_prefix("data:") {
                            let d = data.trim();
                            if d.is_empty() || d == "[DONE]" {
                                continue;
                            }
                            if let Ok(v) = serde_json::from_str::<Value>(d) {
                                if let Some(delta) = v
                                    .pointer("/choices/0/delta/content")
                                    .and_then(Value::as_str)
                                {
                                    if !delta.is_empty() {
                                        if ttft_ms.is_none() {
                                            ttft_ms = Some(started.elapsed().as_millis() as u64);
                                        }
                                        collected.push_str(delta);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Ok::<(), String>(())
        })
        .await;

        let sample = match stream_result {
            Ok(Ok(())) => {
                let total_ms = started.elapsed().as_millis() as u64;
                if collected.is_empty() && !line_buf.trim().is_empty() {
                    if let Ok(v) = serde_json::from_str::<Value>(line_buf.trim()) {
                        if let Some(msg) = v
                            .pointer("/choices/0/message/content")
                            .and_then(Value::as_str)
                        {
                            collected.push_str(msg);
                        }
                    }
                }
                let ok = !collected.trim().is_empty();
                LatencyProbeSample {
                    timestamp_epoch_secs: ts,
                    ok,
                    total_ms: Some(total_ms),
                    ttft_ms: Some(ttft_ms.unwrap_or(total_ms)),
                    status_code: Some(status.as_u16()),
                    error: if ok {
                        None
                    } else {
                        Some(String::from("invalid_probe_response"))
                    },
                }
            }
            Ok(Err(err)) => LatencyProbeSample {
                timestamp_epoch_secs: ts,
                ok: false,
                total_ms: None,
                ttft_ms: None,
                status_code: Some(status.as_u16()),
                error: Some(err),
            },
            Err(_) => LatencyProbeSample {
                timestamp_epoch_secs: ts,
                ok: false,
                total_ms: None,
                ttft_ms: None,
                status_code: Some(status.as_u16()),
                error: Some(String::from("probe_stream_timeout")),
            },
        };
        probe_lease.finish_with_usage(None, None, None, total_bytes, sample.ok);
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_catalog_separates_t1_nano_mini_and_t2_frontier_plus_partners() {
        let models = vec![
            json!({
                "model": {
                    "format": "OpenAI",
                    "name": "gpt-5.4-nano",
                    "version": "2026-03-05",
                    "lifecycleStatus": "GenerallyAvailable",
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "capacity": {"default": 50, "maximum": 1000}}]
                }
            }),
            json!({
                "model": {
                    "format": "OpenAI",
                    "name": "gpt-5.4-mini",
                    "version": "2026-03-05",
                    "lifecycleStatus": "GenerallyAvailable",
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "capacity": {"default": 50, "maximum": 1000}}]
                }
            }),
            json!({
                "model": {
                    "format": "OpenAI",
                    "name": "gpt-5.4",
                    "version": "2026-03-05",
                    "lifecycleStatus": "GenerallyAvailable",
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "capacity": {"default": 30, "maximum": 1000}}]
                }
            }),
            json!({
                "model": {
                    "format": "Anthropic",
                    "name": "claude-sonnet-4-5",
                    "version": "20250929",
                    "lifecycleStatus": "GenerallyAvailable",
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "capacity": {"default": 20, "maximum": 500}}]
                }
            }),
        ];
        let usages = vec![
            json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4-nano"}, "limit": 200.0, "currentValue": 0.0}),
            json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4-mini"}, "limit": 100.0, "currentValue": 50.0}),
            json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4"}, "limit": 100.0, "currentValue": 0.0}),
        ];

        let catalog = classify_catalog_entries("AIServices", &models, &[], &usages);
        let nano = catalog.iter().find(|m| m.family == "gpt-5.4-nano");
        assert_eq!(nano.map(|m| m.tier.as_str()), Some("T1"));
        assert_eq!(nano.map(|m| m.sub_class.as_str()), Some("nano"));
        assert_eq!(nano.map(|m| m.provisionable), Some(true));

        let claude = catalog.iter().find(|m| m.family == "claude-sonnet-4-5");
        assert_eq!(claude.map(|m| m.tier.as_str()), Some("T2"));
        assert_eq!(claude.map(|m| m.is_partner), Some(true));
        assert_eq!(claude.map(|m| m.provisionable), Some(true));

        let plan_both = build_batch_provision_plan(&catalog, "both", true, None);
        assert_eq!(plan_both.len(), 4);

        let oai_catalog = classify_catalog_entries("OpenAI", &models, &[], &usages);
        let claude_oai = oai_catalog.iter().find(|m| m.family == "claude-sonnet-4-5");
        assert_eq!(claude_oai.map(|m| m.status.as_str()), Some("account-kind-mismatch"));
        assert_eq!(claude_oai.map(|m| m.provisionable), Some(false));
    }

    #[test]
    fn t1_routing_selects_fastest_healthy_and_excludes_failed_candidates() {
        let now = 10_000_u64;
        let meta = vec![
            ("fdai-t1-gpt-5.4-mini".into(), "gpt-5.4-mini".into(), "OpenAI".into(), "https://ep.openai.azure.com".into(), "mini".into()),
            ("fdai-t1-gpt-4.1-nano".into(), "gpt-4.1-nano".into(), "OpenAI".into(), "https://ep.openai.azure.com".into(), "nano".into()),
            ("fdai-t1-broken-mini".into(), "gpt-4o-mini".into(), "OpenAI".into(), "https://ep.openai.azure.com".into(), "mini".into()),
        ];
        let mut hist = BTreeMap::new();
        hist.insert("fdai-t1-gpt-5.4-mini".into(), vec![
            LatencyProbeSample { timestamp_epoch_secs: now - 30, ok: true, total_ms: Some(920), ttft_ms: Some(290), status_code: Some(200), error: None },
            LatencyProbeSample { timestamp_epoch_secs: now - 10, ok: true, total_ms: Some(880), ttft_ms: Some(260), status_code: Some(200), error: None },
        ]);
        hist.insert("fdai-t1-gpt-4.1-nano".into(), vec![
            LatencyProbeSample { timestamp_epoch_secs: now - 30, ok: true, total_ms: Some(410), ttft_ms: Some(120), status_code: Some(200), error: None },
            LatencyProbeSample { timestamp_epoch_secs: now - 10, ok: true, total_ms: Some(390), ttft_ms: Some(115), status_code: Some(200), error: None },
        ]);
        hist.insert("fdai-t1-broken-mini".into(), vec![
            LatencyProbeSample { timestamp_epoch_secs: now - 10, ok: false, total_ms: None, ttft_ms: None, status_code: Some(429), error: Some("http_429".into()) },
        ]);
        let snap = compute_t1_routing_snapshot(true, 300, now, &meta, &hist);
        assert_eq!(snap.selection_reason, "latency");
        assert_eq!(snap.selected_deployment.as_deref(), Some("fdai-t1-gpt-4.1-nano"));
        assert_eq!(snap.selected_p50_ms, Some(410));
        let broken = snap.candidates.iter().find(|c| c.deployment == "fdai-t1-broken-mini");
        assert_eq!(broken.map(|c| c.status.as_str()), Some("unhealthy"));
    }

    #[test]
    fn lightweight_models_use_50pct_tpm_and_exclude_expiring_inference() {
        // Fixed reference timestamp: 2026-12-06T00:00:00Z
        let now_2026_12_06 = parse_iso_date_epoch_secs("2026-12-06").unwrap();
        let models = vec![
            json!({
                "model": {
                    "format": "OpenAI",
                    "name": "gpt-6-luna",
                    "version": "2026-09-22",
                    "lifecycleStatus": "GenerallyAvailable",
                    "deprecation": {"inference": "2028-03-11T00:00:00Z"},
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "capacity": {"default": 10, "maximum": 1000}}]
                }
            }),
            json!({
                "model": {
                    "format": "OpenAI",
                    "name": "gpt-5.4-nano",
                    "version": "2026-03-17",
                    "lifecycleStatus": "GenerallyAvailable",
                    "deprecation": {"inference": "2027-09-21T00:00:00Z"},
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "capacity": {"default": 10, "maximum": 100000}}]
                }
            }),
            json!({
                "model": {
                    "format": "Microsoft",
                    "name": "MAI-Code-1.1-Flash",
                    "version": "2026-09-15",
                    "lifecycleStatus": "Preview",
                    "deprecation": {"inference": "2026-12-09T00:00:00Z"},
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "usageName": "AIServices.GlobalStandard.MAI-Code-1.1-Flash", "capacity": {"default": 10, "maximum": 1000000}}]
                }
            }),
            json!({
                "model": {
                    "format": "Microsoft",
                    "name": "MAI-Thinking-1",
                    "version": "2026-06-01",
                    "lifecycleStatus": "Preview",
                    "deprecation": {"inference": "2027-03-02T00:00:00Z"},
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "usageName": "AIServices.GlobalStandard.MAI-Thinking-1", "capacity": {"default": 10, "maximum": 1000000}}]
                }
            }),
            json!({
                "model": {
                    "format": "Microsoft",
                    "name": "Phi-4",
                    "version": "7",
                    "lifecycleStatus": "GenerallyAvailable",
                    "deprecation": {"inference": "2027-01-17T00:00:00Z"},
                    "capabilities": {"chatCompletion": "true"},
                    "skus": [{"name": "GlobalStandard", "usageName": "AIServices.GlobalStandard.Phi-4", "capacity": {"default": 1000, "maximum": 10000}}]
                }
            }),
        ];
        let usages = vec![
            json!({"name": {"value": "OpenAI.GlobalStandard.gpt-6-luna"}, "limit": 1000.0, "currentValue": 0.0}),
            json!({"name": {"value": "OpenAI.GlobalStandard.gpt-5.4-nano"}, "limit": 16000.0, "currentValue": 0.0}),
            json!({"name": {"value": "AIServices.GlobalStandard.MAI-Code-1.1-Flash"}, "limit": 2000.0, "currentValue": 0.0}),
            json!({"name": {"value": "AIServices.GlobalStandard.MAI-Thinking-1"}, "limit": 500.0, "currentValue": 0.0}),
            json!({"name": {"value": "AIServices.GlobalStandard.Phi-4"}, "limit": 1000.0, "currentValue": 0.0}),
        ];

        let catalog = classify_catalog_entries_at("AIServices", &models, &[], &usages, now_2026_12_06);

        let luna = catalog.iter().find(|m| m.family == "gpt-6-luna").unwrap();
        assert_eq!(luna.tier, "T1");
        assert!(luna.provisionable);
        assert_eq!(luna.recommended_capacity_tpm, 500_000);

        let nano = catalog.iter().find(|m| m.family == "gpt-5.4-nano").unwrap();
        assert_eq!(nano.tier, "T1");
        assert_eq!(nano.recommended_capacity_tpm, 8_000_000);

        let mai_code = catalog.iter().find(|m| m.family == "MAI-Code-1.1-Flash").unwrap();
        assert_eq!(mai_code.status, "inference-expiring");
        assert!(!mai_code.provisionable);
        assert_eq!(mai_code.recommended_capacity_tpm, 0);

        let mai_think = catalog.iter().find(|m| m.family == "MAI-Thinking-1").unwrap();
        assert_eq!(mai_think.tier, "T2");
        assert_eq!(mai_think.sub_class, "reasoning");
        assert!(mai_think.provisionable);
        assert_eq!(mai_think.recommended_capacity_tpm, 250_000);

        let phi4 = catalog.iter().find(|m| m.family == "Phi-4").unwrap();
        assert_eq!(phi4.tier, "T1");
        assert!(phi4.provisionable);
        assert_eq!(phi4.recommended_capacity_tpm, 500_000);

        let t1_plan = build_batch_provision_plan(&catalog, "t1_all", true, None);
        let families: BTreeSet<&str> = t1_plan.iter().map(|s| s.family.as_str()).collect();
        assert!(families.contains("gpt-6-luna"));
        assert!(families.contains("gpt-5.4-nano"));
        assert!(!families.contains("MAI-Thinking-1"));
        assert!(families.contains("Phi-4"));
        assert!(!families.contains("MAI-Code-1.1-Flash"));
    }

    #[test]
    fn arm_provision_error_classifier_marks_unavailable_and_expired_as_skippable() {
        assert_eq!(
            classify_arm_provision_error("ARM deployment creation rejected (HTTP 404): ModelNotFound"),
            ("skipped_model_unavailable", true)
        );
        assert_eq!(
            classify_arm_provision_error("ARM deployment creation rejected (HTTP 400): (ServiceModelDeprecating) cannot be used for new deployments"),
            ("skipped_deprecated", true)
        );
        assert_eq!(
            classify_arm_provision_error("ARM deployment creation rejected (HTTP 400): Model is deprecated for inference"),
            ("skipped_deprecated", true)
        );
        assert_eq!(
            classify_arm_provision_error("ARM deployment creation rejected (HTTP 429): InsufficientQuota"),
            ("skipped_quota_exceeded", true)
        );
        assert_eq!(
            classify_arm_provision_error("ARM deployment creation rejected (HTTP 403): AuthorizationFailed"),
            ("failed", false)
        );
    }
}
