// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Safe Zero-Touch-First NVIDIA GPU driver verification, multi-source provenance merge,
//! and Opt-In Tier 4 HITL read-only probe guard engine.
//!
//! Safety principles enforced structurally:
//! - Zero-Touch Read-Only First: Tier 0 (Defender ARG `securityresources`), Tier 1
//!   (Azure Monitor Log Analytics KQL), and Tier 2 (DCGM Exporter / Prometheus) never touch
//!   guest VMs, never install agents, and never trigger driver updates or reboots.
//! - Tier 3 (ARM VM Extension `NvidiaGpuDriverLinux`/`NvidiaGpuDriverWindows`) reports
//!   extension handler versions (`1.x`), NEVER kernel driver versions (`550.x`), so it is
//!   strictly signal-only and cannot produce a `verified_patched` verdict.
//! - Multi-source driver version mismatch fails closed to `conflicting_evidence`.
//! - Tier 4 (Opt-In Azure VM Run Command) is OFF by default and requires all 7 safety guards:
//!   opt-in enablement, exact 1-line read-only whitelist command, Dry-Run digest binding,
//!   distinct human approver != executor, stopped-VM skip, blast-radius/cooldown/timeout caps,
//!   strict regex stdout sanitization (raw stdout discarded), and 2-phase audit records.

#![deny(clippy::all)]

use fdai_contracts::aks_outbound_connector::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Default observation freshness TTL (24 hours).
pub const DEFAULT_OBSERVATION_TTL_SECS: i64 = 86_400;

/// Exact 1-line hardcoded read-only whitelist command for Linux NVIDIA GPU VMs.
pub const TIER4_LINUX_WHITELIST_CMD: &str =
    "nvidia-smi --query-gpu=driver_version,name --format=csv,noheader";

/// Exact 1-line hardcoded read-only whitelist command for Windows NVIDIA GPU VMs.
pub const TIER4_WINDOWS_WHITELIST_CMD: &str =
    "nvidia-smi.exe --query-gpu=driver_version,name --format=csv,noheader";

/// Maximum VMs allowed in a single Tier 4 Opt-In probe batch.
pub const TIER4_MAX_BLAST_RADIUS_VMS: usize = 5;

/// Minimum cooldown between Tier 4 probes on the same VM (1 hour).
pub const TIER4_COOLDOWN_SECS: i64 = 3_600;

/// Maximum execution timeout for a Tier 4 read-only probe (15 seconds).
pub const TIER4_MAX_TIMEOUT_SECS: u64 = 15;

/// Read-only Azure Monitor Log Analytics KQL query for passive Tier 1 NVIDIA driver extraction
/// across `ConfigurationData` (AMA inventory) and `Syslog` (NVRM kernel module load events).
pub const LOG_ANALYTICS_NVIDIA_DRIVER_KQL: &str = r#"union isfuzzy=true
(
    ConfigurationData
    | where TimeGenerated > ago(24h)
    | where ConfigDataType in ("Software", "Daemons")
    | where SoftwareName has_any ("nvidia-driver", "nvidia-kernel", "NVIDIA Display Driver", "NVIDIA Graphics Driver")
    | summarize arg_max(TimeGenerated, CurrentVersion, SoftwareName, _ResourceId) by Computer
    | project TimeGenerated, Computer, ResourceId = _ResourceId, SourceTable = "ConfigurationData", RawText = strcat(SoftwareName, " ", CurrentVersion)
),
(
    Syslog
    | where TimeGenerated > ago(24h)
    | where SyslogMessage has "NVRM: loading NVIDIA"
    | summarize arg_max(TimeGenerated, SyslogMessage, _ResourceId) by Computer
    | project TimeGenerated, Computer, ResourceId = _ResourceId, SourceTable = "Syslog", RawText = SyslogMessage
)
| take 200"#;

/// Collection tier classifying provenance, VM touch posture, and authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuDriverSourceTier {
    /// Tier 0: Azure Resource Graph `securityresources` (Defender for Cloud TVM). Zero-touch.
    Tier0DefenderArg,
    /// Tier 1: Azure Monitor Log Analytics (`ConfigurationData` / `Syslog` / `InsightsMetrics`). Zero-touch.
    Tier1LogAnalytics,
    /// Tier 2: DCGM Exporter / Prometheus telemetry scrape. Zero-touch to VM SSH/RunCommand.
    Tier2DcgmPrometheus,
    /// Tier 3: ARM VM Extension (`NvidiaGpuDriverLinux` / `Windows`). Signal-only (`1.x` != kernel `550.x`).
    Tier3ArmExtensionSignal,
    /// Tier 4: Opt-In HITL-approved 1-line read-only `nvidia-smi` probe. Default OFF.
    Tier4OptInHitlProbe,
}

impl GpuDriverSourceTier {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tier0DefenderArg => "tier0_defender_arg",
            Self::Tier1LogAnalytics => "tier1_log_analytics",
            Self::Tier2DcgmPrometheus => "tier2_dcgm_prometheus",
            Self::Tier3ArmExtensionSignal => "tier3_arm_extension_signal",
            Self::Tier4OptInHitlProbe => "tier4_opt_in_hitl_probe",
        }
    }

    #[must_use]
    pub const fn display_label_en(self) -> &'static str {
        match self {
            Self::Tier0DefenderArg => "Tier 0 · Defender for Cloud ARG (Zero-Touch)",
            Self::Tier1LogAnalytics => "Tier 1 · Azure Monitor Log Analytics (Zero-Touch)",
            Self::Tier2DcgmPrometheus => "Tier 2 · DCGM Exporter / Prometheus (Read-Only Telemetry)",
            Self::Tier3ArmExtensionSignal => {
                "Tier 3 · ARM VM Extension Signal Only (Non-Authoritative)"
            }
            Self::Tier4OptInHitlProbe => "Tier 4 · Opt-In HITL Read-Only Probe (1-Line Whitelist)",
        }
    }

    /// Higher rank wins primary provenance when multiple authoritative sources agree on version.
    /// Conflicting versions ALWAYS fail closed regardless of rank.
    #[must_use]
    pub const fn priority_rank(self) -> u8 {
        match self {
            Self::Tier2DcgmPrometheus => 50,
            Self::Tier4OptInHitlProbe => 45,
            Self::Tier0DefenderArg => 40,
            Self::Tier1LogAnalytics => 30,
            Self::Tier3ArmExtensionSignal => 10,
        }
    }

    /// Only Tiers 0, 1, 2, and 4 measure kernel driver versions. Tier 3 is strictly signal-only.
    #[must_use]
    pub const fn is_authoritative_driver_source(self) -> bool {
        !matches!(self, Self::Tier3ArmExtensionSignal)
    }

    /// True only for Tier 4 Opt-In probes; Tiers 0-3 never execute commands inside a guest VM.
    #[must_use]
    pub const fn touches_vm(self) -> bool {
        matches!(self, Self::Tier4OptInHitlProbe)
    }

    #[must_use]
    pub fn parse_lossy(raw: &str) -> Self {
        let low = raw.trim().to_ascii_lowercase();
        if low.contains("tier0") || low.contains("defender") || low.contains("securityresources") {
            Self::Tier0DefenderArg
        } else if low.contains("tier1") || low.contains("log_analytics") || low.contains("ama") {
            Self::Tier1LogAnalytics
        } else if low.contains("tier2") || low.contains("dcgm") || low.contains("prometheus") {
            Self::Tier2DcgmPrometheus
        } else if low.contains("tier3") || low.contains("extension") {
            Self::Tier3ArmExtensionSignal
        } else if low.contains("tier4") || low.contains("hitl") || low.contains("run_command") {
            Self::Tier4OptInHitlProbe
        } else {
            Self::Tier2DcgmPrometheus
        }
    }
}

/// 5 honest epistemic states for GPU driver vulnerability verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GpuDriverEpistemicState {
    VerifiedVulnerable,
    VerifiedPatched,
    Unmeasured,
    StaleEvidence,
    ConflictingEvidence,
}

impl GpuDriverEpistemicState {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::VerifiedVulnerable => "verified_vulnerable",
            Self::VerifiedPatched => "verified_patched",
            Self::Unmeasured => "unmeasured",
            Self::StaleEvidence => "stale_evidence",
            Self::ConflictingEvidence => "conflicting_evidence",
        }
    }
}

/// Single provenance-tagged GPU driver observation from one collector tier.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuDriverObservation {
    pub resource_ref: String,
    pub vm_name: String,
    pub driver_version: Option<String>,
    pub cuda_version: Option<String>,
    pub extension_version: Option<String>,
    pub gpu_model: Option<String>,
    pub source_tier: GpuDriverSourceTier,
    pub source_provider: String,
    pub observed_at: String,
    pub age_seconds: i64,
    pub freshness_ttl_seconds: i64,
    pub read_only: bool,
    pub vm_touched: bool,
    pub provenance_summary: String,
}

/// Concise source record included in merged provenance payloads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DriverSourceEvidenceRef {
    pub source_tier: GpuDriverSourceTier,
    pub source_provider: String,
    pub driver_version: Option<String>,
    pub extension_version: Option<String>,
    pub observed_at: String,
    pub age_seconds: i64,
    pub stale: bool,
    pub vm_touched: bool,
}

/// Merged multi-source evidence for one GPU VM node.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergedGpuDriverEvidence {
    pub primary_driver_version: Option<String>,
    pub primary_cuda_version: Option<String>,
    pub primary_source_tier: Option<GpuDriverSourceTier>,
    pub primary_source_provider: Option<String>,
    pub epistemic_state: GpuDriverEpistemicState,
    pub conflicting_sources: Vec<DriverSourceEvidenceRef>,
    pub verified_sources: Vec<DriverSourceEvidenceRef>,
    pub stale_sources: Vec<DriverSourceEvidenceRef>,
    pub extension_signal_only: bool,
    pub extension_version: Option<String>,
    pub oldest_age_seconds: Option<i64>,
    pub freshness_ttl_seconds: i64,
    pub read_only: bool,
    pub vm_touched: bool,
}

/// Strict validator for NVIDIA GPU kernel driver version strings:
/// matches `^\d{3}\.\d{2,3}(\.\d{2})?$` with major branch in `300..=999`.
/// Explicitly rejects ARM VM Extension versions (`1.9.0`), IPv4s, dates, and metacharacters.
#[must_use]
pub fn parse_strict_nvidia_driver_version(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 12 {
        return None;
    }
    if !trimmed.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    if parts[0].len() != 3 || !(2..=3).contains(&parts[1].len()) {
        return None;
    }
    if let Some(patch) = parts.get(2) {
        if patch.len() != 2 {
            return None;
        }
    }
    let major: u32 = parts[0].parse().ok()?;
    if !(300..=999).contains(&major) {
        return None;
    }
    let _minor: u32 = parts[1].parse().ok()?;
    if let Some(patch) = parts.get(2) {
        let _p: u32 = patch.parse().ok()?;
    }
    Some(trimmed.to_string())
}

/// Extracts a strictly validated NVIDIA driver version token from structured prose such as
/// `NVRM: loading NVIDIA UNIX x86_64 Kernel Module 550.90.07` or Defender TVM software rows.
#[must_use]
pub fn extract_driver_version_token_from_text(text: &str) -> Option<String> {
    let low = text.to_ascii_lowercase();
    if !low.contains("nvidia") && !low.contains("nvrm") && !low.contains("dcgm") {
        return None;
    }
    for raw_token in text.split(|c: char| {
        !(c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
    }) {
        let cleaned = raw_token.trim_matches(|c: char| c == '.' || c == '-' || c == '_');
        if let Some(ver) = parse_strict_nvidia_driver_version(cleaned) {
            return Some(ver);
        }
        // Handle package strings like `nvidia-driver-550-550.127.05` or `550.90.07-0ubuntu1`
        for sub in cleaned.split(['-', '_']) {
            let sub_clean = sub.trim_matches('.');
            if let Some(ver) = parse_strict_nvidia_driver_version(sub_clean) {
                return Some(ver);
            }
        }
    }
    None
}

/// Returns `true` when an Azure VM power state string indicates the VM is stopped/deallocated.
#[must_use]
pub fn is_stopped_power_state(power_state: &str) -> bool {
    let low = power_state.trim().to_ascii_lowercase();
    low.contains("deallocated")
        || low.contains("deallocating")
        || low.contains("stopped")
        || low.contains("stopping")
        || low == "off"
}

fn normalize_vm_name_from_resource_id(resource_id: &str) -> String {
    resource_id
        .rsplit('/')
        .next()
        .unwrap_or(resource_id)
        .trim()
        .to_string()
}

/// Tier 0 Zero-Touch Extractor: parses Azure Resource Graph `securityresources` rows
/// (Microsoft Defender for Cloud TVM software inventory & vulnerability sub-assessments)
/// without touching guest VMs or requiring extra permissions.
#[must_use]
pub fn extract_gpu_driver_from_defender_arg_rows(
    rows: &[Value],
    observed_at: &str,
) -> Vec<GpuDriverObservation> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

    for row in rows.iter().take(8_192) {
        let props = row.get("properties").unwrap_or(row);
        let addl = props.get("additionalData").unwrap_or(&Value::Null);

        let resource_id = props
            .pointer("/resourceDetails/Id")
            .or_else(|| props.pointer("/resourceDetails/id"))
            .or_else(|| props.pointer("/resourceDetails/ResourceId"))
            .or_else(|| row.get("resourceId"))
            .or_else(|| row.get("id"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if resource_id.is_empty() {
            continue;
        }

        let display_name = props
            .get("displayName")
            .or_else(|| addl.get("softwareName"))
            .or_else(|| addl.get("productName"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let vendor = addl
            .get("softwareVendor")
            .or_else(|| addl.get("vendor"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let description = props
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("");

        let context_blob = format!("{vendor} {display_name} {description}");
        let context_low = context_blob.to_ascii_lowercase();
        if !context_low.contains("nvidia") {
            continue;
        }

        let direct_ver = addl
            .get("softwareVersion")
            .or_else(|| addl.get("installedVersion"))
            .or_else(|| addl.get("driverVersion"))
            .or_else(|| props.get("softwareVersion"))
            .and_then(Value::as_str)
            .and_then(parse_strict_nvidia_driver_version);

        let driver_version = direct_ver
            .or_else(|| extract_driver_version_token_from_text(&context_blob));
        let Some(ver) = driver_version else {
            continue;
        };

        let dedup_key = (resource_id.to_ascii_lowercase(), ver.clone());
        if !seen.insert(dedup_key) {
            continue;
        }

        let vm_name = normalize_vm_name_from_resource_id(resource_id);
        out.push(GpuDriverObservation {
            resource_ref: resource_id.to_string(),
            vm_name,
            driver_version: Some(ver),
            cuda_version: None,
            extension_version: None,
            gpu_model: None,
            source_tier: GpuDriverSourceTier::Tier0DefenderArg,
            source_provider: String::from("defender_for_cloud_securityresources"),
            observed_at: observed_at.to_string(),
            age_seconds: 0,
            freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
            read_only: true,
            vm_touched: false,
            provenance_summary: String::from(
                "Zero-Touch read from Defender for Cloud ARG securityresources",
            ),
        });
    }

    out
}

/// Tier 1 Zero-Touch Extractor: parses Azure Monitor Log Analytics query response JSON
/// (`{ "tables": [{ "columns": [...], "rows": [...] }] }`) produced by
/// `LOG_ANALYTICS_NVIDIA_DRIVER_KQL`.
#[must_use]
pub fn extract_gpu_driver_from_log_analytics_tables(
    payload: &Value,
    observed_at: &str,
) -> Vec<GpuDriverObservation> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();

    let Some(tables) = payload.get("tables").and_then(Value::as_array) else {
        return out;
    };

    for table in tables {
        let Some(cols) = table.get("columns").and_then(Value::as_array) else {
            continue;
        };
        let Some(rows) = table.get("rows").and_then(Value::as_array) else {
            continue;
        };
        let mut col_idx: BTreeMap<String, usize> = BTreeMap::new();
        for (i, c) in cols.iter().enumerate() {
            if let Some(name) = c.get("name").and_then(Value::as_str) {
                col_idx.insert(name.to_ascii_lowercase(), i);
            }
        }
        let get_str = |row: &[Value], names: &[&str]| -> String {
            for name in names {
                if let Some(&idx) = col_idx.get(&name.to_ascii_lowercase()) {
                    if let Some(s) = row.get(idx).and_then(Value::as_str) {
                        let t = s.trim();
                        if !t.is_empty() {
                            return t.to_string();
                        }
                    }
                }
            }
            String::new()
        };

        for row_val in rows.iter().take(2_048) {
            let Some(row) = row_val.as_array() else {
                continue;
            };
            let raw_text = get_str(row, &["RawText", "SyslogMessage", "CurrentVersion", "RenderedDescription"]);
            let software_name = get_str(row, &["SoftwareName", "SourceTable"]);
            let combined = format!("{software_name} {raw_text}");
            let Some(ver) = extract_driver_version_token_from_text(&combined) else {
                continue;
            };
            let computer = get_str(row, &["Computer", "HostName", "NodeName"]);
            let resource_id = get_str(row, &["ResourceId", "_ResourceId"]);
            let resource_ref = if !resource_id.is_empty() {
                resource_id
            } else if !computer.is_empty() {
                format!("log-analytics://computer/{computer}")
            } else {
                continue;
            };
            let vm_name = if !computer.is_empty() {
                computer
            } else {
                normalize_vm_name_from_resource_id(&resource_ref)
            };
            let row_ts = {
                let ts = get_str(row, &["TimeGenerated", "Timestamp"]);
                if ts.is_empty() {
                    observed_at.to_string()
                } else {
                    ts
                }
            };

            let dedup_key = (resource_ref.to_ascii_lowercase(), ver.clone());
            if !seen.insert(dedup_key) {
                continue;
            }
            let src_table = get_str(row, &["SourceTable"]);
            out.push(GpuDriverObservation {
                resource_ref,
                vm_name,
                driver_version: Some(ver),
                cuda_version: None,
                extension_version: None,
                gpu_model: None,
                source_tier: GpuDriverSourceTier::Tier1LogAnalytics,
                source_provider: if src_table.is_empty() {
                    String::from("azure_monitor_log_analytics")
                } else {
                    format!("azure_monitor_log_analytics:{src_table}")
                },
                observed_at: row_ts,
                age_seconds: 0,
                freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
                read_only: true,
                vm_touched: false,
                provenance_summary: String::from(
                    "Zero-Touch read from Azure Monitor Log Analytics KQL",
                ),
            });
        }
    }

    out
}

fn extract_prom_label<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=\"");
    let start = line.find(&needle)? + needle.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val)
    }
}

/// Tier 2 Zero-Touch Extractor: parses DCGM Exporter / Prometheus exposition lines
/// (e.g., `DCGM_FI_DEV_GPU_UTIL{...,Driver="550.90.07",modelName="NVIDIA H100 80GB HBM3"}`)
/// or JSON telemetry payloads containing `driver_version` / `nvidia_driver_version`.
#[must_use]
pub fn extract_gpu_driver_from_dcgm_metrics(
    metrics_text: &str,
    resource_ref: &str,
    vm_name: &str,
    observed_at: &str,
) -> Vec<GpuDriverObservation> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    // First support structured JSON telemetry payload from DCGM / Prometheus bridge.
    let trimmed = metrics_text.trim();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            let items: Vec<&Value> = match &val {
                Value::Array(arr) => arr.iter().collect(),
                Value::Object(_) => vec![&val],
                _ => Vec::new(),
            };
            for item in items {
                let raw_ver = item
                    .get("driver_version")
                    .or_else(|| item.get("nvidia_driver_version"))
                    .or_else(|| item.get("Driver"))
                    .and_then(Value::as_str);
                let Some(ver) = raw_ver.and_then(parse_strict_nvidia_driver_version) else {
                    continue;
                };
                if !seen.insert(ver.clone()) {
                    continue;
                }
                let model = item
                    .get("model")
                    .or_else(|| item.get("modelName"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                let cuda = item
                    .get("cuda_version")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                out.push(GpuDriverObservation {
                    resource_ref: resource_ref.to_string(),
                    vm_name: vm_name.to_string(),
                    driver_version: Some(ver),
                    cuda_version: cuda,
                    extension_version: None,
                    gpu_model: model,
                    source_tier: GpuDriverSourceTier::Tier2DcgmPrometheus,
                    source_provider: String::from("dcgm_exporter_json"),
                    observed_at: observed_at.to_string(),
                    age_seconds: 0,
                    freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
                    read_only: true,
                    vm_touched: false,
                    provenance_summary: String::from(
                        "Read-only telemetry scrape from DCGM Exporter / Prometheus",
                    ),
                });
            }
            return out;
        }
    }

    for line in metrics_text.lines().take(4_096) {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if !l.contains("DCGM_") && !l.contains("nvidia_smi_") && !l.contains("nvidia_gpu_") {
            continue;
        }
        let raw_driver = extract_prom_label(l, "Driver")
            .or_else(|| extract_prom_label(l, "driver_version"))
            .or_else(|| extract_prom_label(l, "nvidia_driver_version"));
        let Some(ver) = raw_driver.and_then(parse_strict_nvidia_driver_version) else {
            continue;
        };
        if !seen.insert(ver.clone()) {
            continue;
        }
        let model = extract_prom_label(l, "modelName")
            .or_else(|| extract_prom_label(l, "gpu_model"))
            .map(ToOwned::to_owned);
        let cuda = extract_prom_label(l, "cuda_version")
            .or_else(|| extract_prom_label(l, "CUDA"))
            .map(ToOwned::to_owned);
        out.push(GpuDriverObservation {
            resource_ref: resource_ref.to_string(),
            vm_name: vm_name.to_string(),
            driver_version: Some(ver),
            cuda_version: cuda,
            extension_version: None,
            gpu_model: model,
            source_tier: GpuDriverSourceTier::Tier2DcgmPrometheus,
            source_provider: String::from("dcgm_exporter_prometheus"),
            observed_at: observed_at.to_string(),
            age_seconds: 0,
            freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
            read_only: true,
            vm_touched: false,
            provenance_summary: String::from(
                "Read-only telemetry scrape from DCGM Exporter / Prometheus",
            ),
        });
    }

    out
}

/// Tier 3 Auxiliary Signal Extractor: detects Azure ARM VM Extensions
/// `NvidiaGpuDriverLinux` or `NvidiaGpuDriverWindows`.
///
/// INVARIANT: `driver_version` is ALWAYS `None`. Extension handler versions (`1.9`, `1.12`)
/// are NOT NVIDIA kernel driver versions (`550.x`) and MUST NEVER mark a VM as patched.
#[must_use]
pub fn extract_gpu_extension_signal_from_arm_doc(
    arm_doc: &Value,
    resource_ref: &str,
    vm_name: &str,
    observed_at: &str,
) -> Option<GpuDriverObservation> {
    let candidate_arrays = [
        arm_doc.get("resources").and_then(Value::as_array),
        arm_doc
            .pointer("/properties/extensions")
            .and_then(Value::as_array),
        arm_doc
            .pointer("/properties/instanceView/extensions")
            .and_then(Value::as_array),
        arm_doc
            .pointer("/properties/properties/instanceView/extensions")
            .and_then(Value::as_array),
    ];

    for arr in candidate_arrays.into_iter().flatten() {
        for ext in arr {
            let ext_name = ext.get("name").and_then(Value::as_str).unwrap_or("");
            let ext_type = ext
                .pointer("/properties/type")
                .or_else(|| ext.get("type"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let low = format!("{ext_name} {ext_type}").to_ascii_lowercase();
            if !low.contains("nvidiagpudriverlinux") && !low.contains("nvidiagpudriverwindows") {
                continue;
            }
            let handler_ver = ext
                .pointer("/properties/typeHandlerVersion")
                .or_else(|| ext.get("typeHandlerVersion"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("installed");

            return Some(GpuDriverObservation {
                resource_ref: resource_ref.to_string(),
                vm_name: vm_name.to_string(),
                // STRUCTURAL INVARIANT: never populate driver_version from ARM extension version!
                driver_version: None,
                cuda_version: None,
                extension_version: Some(handler_ver.to_string()),
                gpu_model: None,
                source_tier: GpuDriverSourceTier::Tier3ArmExtensionSignal,
                source_provider: String::from("azure_arm_vm_extension"),
                observed_at: observed_at.to_string(),
                age_seconds: 0,
                freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
                read_only: true,
                vm_touched: false,
                provenance_summary: format!(
                    "ARM VM Extension signal only ({handler_ver}); handler version != kernel driver version and cannot certify patched state"
                ),
            });
        }
    }

    None
}

/// Merges multiple provenance-tagged observations for the same GPU node.
///
/// Invariants:
/// 1. Observations older than `ttl_secs` (or their own `freshness_ttl_seconds`) are classified stale.
/// 2. Tier 3 ARM Extension observations NEVER act as authoritative driver versions.
/// 3. If 2+ fresh authoritative observations report different driver versions, fail closed to
///    `GpuDriverEpistemicState::ConflictingEvidence` and clear `primary_driver_version`.
#[must_use]
pub fn merge_gpu_driver_observations(
    observations: &[GpuDriverObservation],
    ttl_secs: i64,
) -> MergedGpuDriverEvidence {
    let effective_ttl = if ttl_secs > 0 {
        ttl_secs
    } else {
        DEFAULT_OBSERVATION_TTL_SECS
    };

    let mut fresh_authoritative: Vec<&GpuDriverObservation> = Vec::new();
    let mut stale_sources: Vec<DriverSourceEvidenceRef> = Vec::new();
    let mut extension_version: Option<String> = None;
    let mut oldest_age: Option<i64> = None;
    let mut any_vm_touched = false;
    let mut all_read_only = true;

    for obs in observations {
        if obs.vm_touched || obs.source_tier.touches_vm() {
            any_vm_touched = true;
        }
        if !obs.read_only {
            all_read_only = false;
        }
        oldest_age = Some(oldest_age.map_or(obs.age_seconds, |cur| cur.max(obs.age_seconds)));

        if obs.source_tier == GpuDriverSourceTier::Tier3ArmExtensionSignal {
            if extension_version.is_none() {
                extension_version = obs.extension_version.clone();
            }
            continue;
        }

        let obs_ttl = if obs.freshness_ttl_seconds > 0 {
            obs.freshness_ttl_seconds.min(effective_ttl)
        } else {
            effective_ttl
        };
        let valid_driver = obs
            .driver_version
            .as_deref()
            .and_then(parse_strict_nvidia_driver_version);

        if obs.age_seconds > obs_ttl {
            stale_sources.push(DriverSourceEvidenceRef {
                source_tier: obs.source_tier,
                source_provider: obs.source_provider.clone(),
                driver_version: valid_driver,
                extension_version: obs.extension_version.clone(),
                observed_at: obs.observed_at.clone(),
                age_seconds: obs.age_seconds,
                stale: true,
                vm_touched: obs.vm_touched,
            });
            continue;
        }

        if valid_driver.is_some() {
            fresh_authoritative.push(obs);
        }
    }

    let distinct_versions: BTreeSet<String> = fresh_authoritative
        .iter()
        .filter_map(|o| {
            o.driver_version
                .as_deref()
                .and_then(parse_strict_nvidia_driver_version)
        })
        .collect();

    if distinct_versions.len() > 1 {
        let conflicting_sources = fresh_authoritative
            .iter()
            .map(|o| DriverSourceEvidenceRef {
                source_tier: o.source_tier,
                source_provider: o.source_provider.clone(),
                driver_version: o
                    .driver_version
                    .as_deref()
                    .and_then(parse_strict_nvidia_driver_version),
                extension_version: o.extension_version.clone(),
                observed_at: o.observed_at.clone(),
                age_seconds: o.age_seconds,
                stale: false,
                vm_touched: o.vm_touched,
            })
            .collect();
        return MergedGpuDriverEvidence {
            primary_driver_version: None,
            primary_cuda_version: None,
            primary_source_tier: None,
            primary_source_provider: None,
            epistemic_state: GpuDriverEpistemicState::ConflictingEvidence,
            conflicting_sources,
            verified_sources: Vec::new(),
            stale_sources,
            extension_signal_only: false,
            extension_version,
            oldest_age_seconds: oldest_age,
            freshness_ttl_seconds: effective_ttl,
            read_only: all_read_only,
            vm_touched: any_vm_touched,
        };
    }

    if let Some(agreed_ver) = distinct_versions.into_iter().next() {
        fresh_authoritative.sort_by(|a, b| {
            b.source_tier
                .priority_rank()
                .cmp(&a.source_tier.priority_rank())
                .then_with(|| a.age_seconds.cmp(&b.age_seconds))
        });
        let primary = fresh_authoritative[0];
        let primary_cuda = fresh_authoritative
            .iter()
            .find_map(|o| o.cuda_version.clone());
        let verified_sources = fresh_authoritative
            .iter()
            .map(|o| DriverSourceEvidenceRef {
                source_tier: o.source_tier,
                source_provider: o.source_provider.clone(),
                driver_version: Some(agreed_ver.clone()),
                extension_version: o.extension_version.clone(),
                observed_at: o.observed_at.clone(),
                age_seconds: o.age_seconds,
                stale: false,
                vm_touched: o.vm_touched,
            })
            .collect();
        return MergedGpuDriverEvidence {
            primary_driver_version: Some(agreed_ver),
            primary_cuda_version: primary_cuda,
            primary_source_tier: Some(primary.source_tier),
            primary_source_provider: Some(primary.source_provider.clone()),
            // Caller refines into VerifiedVulnerable / VerifiedPatched after CVE comparison;
            // default to Unmeasured until CVE cross-reference confirms status.
            epistemic_state: GpuDriverEpistemicState::Unmeasured,
            conflicting_sources: Vec::new(),
            verified_sources,
            stale_sources,
            extension_signal_only: false,
            extension_version,
            oldest_age_seconds: oldest_age,
            freshness_ttl_seconds: effective_ttl,
            read_only: all_read_only,
            vm_touched: any_vm_touched,
        };
    }

    if !stale_sources.is_empty() {
        return MergedGpuDriverEvidence {
            primary_driver_version: None,
            primary_cuda_version: None,
            primary_source_tier: None,
            primary_source_provider: None,
            epistemic_state: GpuDriverEpistemicState::StaleEvidence,
            conflicting_sources: Vec::new(),
            verified_sources: Vec::new(),
            stale_sources,
            extension_signal_only: extension_version.is_some(),
            extension_version,
            oldest_age_seconds: oldest_age,
            freshness_ttl_seconds: effective_ttl,
            read_only: all_read_only,
            vm_touched: any_vm_touched,
        };
    }

    MergedGpuDriverEvidence {
        primary_driver_version: None,
        primary_cuda_version: None,
        primary_source_tier: if extension_version.is_some() {
            Some(GpuDriverSourceTier::Tier3ArmExtensionSignal)
        } else {
            None
        },
        primary_source_provider: if extension_version.is_some() {
            Some(String::from("azure_arm_vm_extension"))
        } else {
            None
        },
        epistemic_state: GpuDriverEpistemicState::Unmeasured,
        conflicting_sources: Vec::new(),
        verified_sources: Vec::new(),
        stale_sources: Vec::new(),
        extension_signal_only: extension_version.is_some(),
        extension_version,
        oldest_age_seconds: oldest_age,
        freshness_ttl_seconds: effective_ttl,
        read_only: all_read_only,
        vm_touched: any_vm_touched,
    }
}

/// Resolves final 5-state epistemic classification by combining merged provenance with
/// NVIDIA CVE branch match counts. Never upgrades ConflictingEvidence, StaleEvidence, or
/// Tier 3 Extension-only nodes to VerifiedPatched.
#[must_use]
pub fn classify_driver_epistemic_state(
    merged: &MergedGpuDriverEvidence,
    vulnerable_cve_count: usize,
    patched_checked_count: usize,
) -> GpuDriverEpistemicState {
    match merged.epistemic_state {
        GpuDriverEpistemicState::ConflictingEvidence => {
            GpuDriverEpistemicState::ConflictingEvidence
        }
        GpuDriverEpistemicState::StaleEvidence => GpuDriverEpistemicState::StaleEvidence,
        _ => {
            if merged.primary_driver_version.is_none() || merged.extension_signal_only {
                GpuDriverEpistemicState::Unmeasured
            } else if vulnerable_cve_count > 0 {
                GpuDriverEpistemicState::VerifiedVulnerable
            } else if patched_checked_count > 0 {
                GpuDriverEpistemicState::VerifiedPatched
            } else {
                GpuDriverEpistemicState::Unmeasured
            }
        }
    }
}

// ============================================================================
// Phase 3: Opt-In Tier 4 HITL Read-Only Probe Engine & 7 Safety Guards
// ============================================================================

/// Policy governing Opt-In Tier 4 read-only GPU driver probes.
/// `Default` ALWAYS sets `opt_in_enabled = false`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier4ProbePolicy {
    pub opt_in_enabled: bool,
    pub max_blast_radius_vms: usize,
    pub cooldown_secs: i64,
    pub timeout_secs: u64,
    pub require_distinct_approver: bool,
    pub skip_stopped_vms: bool,
}

impl Default for Tier4ProbePolicy {
    fn default() -> Self {
        Self {
            opt_in_enabled: false,
            max_blast_radius_vms: TIER4_MAX_BLAST_RADIUS_VMS,
            cooldown_secs: TIER4_COOLDOWN_SECS,
            timeout_secs: TIER4_MAX_TIMEOUT_SECS,
            require_distinct_approver: true,
            skip_stopped_vms: true,
        }
    }
}

/// Target VM descriptor for Tier 4 Dry-Run / Guard evaluation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier4ProbeTarget {
    pub resource_ref: String,
    pub vm_name: String,
    pub os_type: String,
    pub power_state: String,
    pub last_probe_age_secs: Option<i64>,
}

/// Deterministic Dry-Run preview generated before any Tier 4 probe approval.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier4ProbeDryRunPlan {
    pub plan_id: String,
    pub dry_run_digest: String,
    pub eligible_targets: Vec<Tier4ProbeTarget>,
    pub skipped_stopped_targets: Vec<String>,
    pub cooldown_blocked_targets: Vec<String>,
    pub whitelisted_commands: BTreeMap<String, String>,
    pub blast_radius_count: usize,
    pub max_blast_radius_vms: usize,
    pub timeout_secs: u64,
    pub cooldown_secs: i64,
    pub read_only: bool,
    pub no_reboot: bool,
    pub no_driver_mutation: bool,
    pub opt_in_enabled: bool,
    pub ready_for_approval: bool,
    pub denial_reasons: Vec<String>,
}

/// HITL approval submission bound to a specific Dry-Run digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier4ProbeApprovalRequest {
    pub dry_run_digest: String,
    pub requested_by: String,
    pub approved_by: String,
    pub executor_identity: String,
    pub approval_reason: String,
    pub command_override: Option<String>,
    pub timeout_secs: u64,
}

/// Verdict of the 7-guard Tier 4 safety gate.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum Tier4GuardDecision {
    Allowed {
        eligible_count: usize,
        skipped_stopped_count: usize,
    },
    SkippedAllStopped {
        skipped_vms: Vec<String>,
    },
    Denied {
        code: String,
        reason: String,
    },
}

/// 2-Phase audit lifecycle for Tier 4 read-only probes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier4AuditPhase {
    Phase1PreExecutionReserved,
    Phase2CompletedVerified,
    Phase2Denied,
    Phase2Failed,
}

/// Structured 2-phase audit record persisted for every Tier 4 probe attempt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tier4AuditRecord {
    pub audit_id: String,
    pub phase: Tier4AuditPhase,
    pub dry_run_digest: String,
    pub requested_by: String,
    pub approved_by: String,
    pub executor_identity: String,
    pub target_resource_refs: Vec<String>,
    pub whitelisted_commands: Vec<String>,
    pub decision_code: String,
    pub driver_versions_observed: BTreeMap<String, String>,
    pub raw_stdout_discarded: bool,
    pub read_only: bool,
    pub no_reboot: bool,
    pub no_driver_mutation: bool,
    pub timestamp_utc: String,
}

/// Returns the sole hardcoded read-only 1-line command permitted for the given OS.
#[must_use]
pub fn whitelisted_probe_command_for_os(os_type: &str) -> Option<&'static str> {
    let low = os_type.trim().to_ascii_lowercase();
    if low.is_empty() || low.contains("linux") || low.contains("ubuntu") || low.contains("rhel") {
        Some(TIER4_LINUX_WHITELIST_CMD)
    } else if low.contains("windows") || low.contains("win") {
        Some(TIER4_WINDOWS_WHITELIST_CMD)
    } else {
        None
    }
}

/// Strictly validates that `command` matches the exact 1-line read-only whitelist for `os_type`.
#[must_use]
pub fn validate_whitelisted_probe_command(os_type: &str, command: &str) -> bool {
    let Some(expected) = whitelisted_probe_command_for_os(os_type) else {
        return false;
    };
    command == expected
}

/// Builds a deterministic, zero-execution Dry-Run preview plan for Tier 4 Opt-In probes.
#[must_use]
pub fn build_tier4_dry_run_plan(
    policy: &Tier4ProbePolicy,
    targets: &[Tier4ProbeTarget],
    requested_timeout_secs: Option<u64>,
) -> Tier4ProbeDryRunPlan {
    let max_blast = policy.max_blast_radius_vms.clamp(1, TIER4_MAX_BLAST_RADIUS_VMS);
    let cooldown = policy.cooldown_secs.max(TIER4_COOLDOWN_SECS);
    let requested_timeout = requested_timeout_secs.unwrap_or(policy.timeout_secs);
    let effective_timeout = requested_timeout.clamp(1, TIER4_MAX_TIMEOUT_SECS);

    let mut eligible_targets = Vec::new();
    let mut skipped_stopped_targets = Vec::new();
    let mut cooldown_blocked_targets = Vec::new();
    let mut whitelisted_commands = BTreeMap::new();
    let mut denial_reasons = Vec::new();

    if !policy.opt_in_enabled {
        denial_reasons.push(String::from(
            "opt_in_disabled: Tier 4 read-only VM probe is OFF by default; enable explicit opt-in policy first",
        ));
    }
    if targets.is_empty() {
        denial_reasons.push(String::from("no_targets: at least one NVIDIA GPU VM target is required"));
    }
    if requested_timeout > TIER4_MAX_TIMEOUT_SECS {
        denial_reasons.push(format!(
            "timeout_exceeded: requested {requested_timeout}s exceeds hard safety cap of {TIER4_MAX_TIMEOUT_SECS}s"
        ));
    }

    for target in targets {
        if policy.skip_stopped_vms && is_stopped_power_state(&target.power_state) {
            skipped_stopped_targets.push(target.vm_name.clone());
            continue;
        }
        if let Some(age) = target.last_probe_age_secs {
            if age < cooldown {
                cooldown_blocked_targets.push(target.vm_name.clone());
                continue;
            }
        }
        if let Some(cmd) = whitelisted_probe_command_for_os(&target.os_type) {
            whitelisted_commands.insert(target.vm_name.clone(), cmd.to_string());
            eligible_targets.push(target.clone());
        } else {
            denial_reasons.push(format!(
                "unsupported_os: target '{}' has unsupported OS '{}'",
                target.vm_name, target.os_type
            ));
        }
    }

    if !cooldown_blocked_targets.is_empty() {
        denial_reasons.push(format!(
            "cooldown_active: {} VM(s) probed within {}s cooldown window",
            cooldown_blocked_targets.len(),
            cooldown
        ));
    }
    if eligible_targets.len() > max_blast {
        denial_reasons.push(format!(
            "blast_radius_exceeded: {} eligible VMs exceed safety cap of {}",
            eligible_targets.len(),
            max_blast
        ));
    }

    let canonical_payload = json!({
        "eligible_refs": eligible_targets.iter().map(|t| &t.resource_ref).collect::<Vec<_>>(),
        "skipped_stopped": &skipped_stopped_targets,
        "whitelisted_commands": &whitelisted_commands,
        "timeout_secs": effective_timeout,
        "read_only": true,
        "no_reboot": true,
        "no_driver_mutation": true
    });
    let digest = format!(
        "sha256:{}",
        sha256_hex(canonical_payload.to_string().as_bytes())
    );
    let plan_id = format!("gpu-probe-plan-{}", &digest[7..19]);

    let ready_for_approval = denial_reasons.is_empty() && !eligible_targets.is_empty();

    Tier4ProbeDryRunPlan {
        plan_id,
        dry_run_digest: digest,
        blast_radius_count: eligible_targets.len(),
        eligible_targets,
        skipped_stopped_targets,
        cooldown_blocked_targets,
        whitelisted_commands,
        max_blast_radius_vms: max_blast,
        timeout_secs: effective_timeout,
        cooldown_secs: cooldown,
        read_only: true,
        no_reboot: true,
        no_driver_mutation: true,
        opt_in_enabled: policy.opt_in_enabled,
        ready_for_approval,
        denial_reasons,
    }
}

/// Evaluates all 7 safety guards before any Tier 4 Opt-In read-only probe can execute.
#[must_use]
pub fn evaluate_tier4_probe_guards(
    policy: &Tier4ProbePolicy,
    plan: &Tier4ProbeDryRunPlan,
    approval: &Tier4ProbeApprovalRequest,
) -> Tier4GuardDecision {
    // Guard 1: Opt-In Default OFF
    if !policy.opt_in_enabled {
        return Tier4GuardDecision::Denied {
            code: String::from("opt_in_disabled"),
            reason: String::from(
                "Tier 4 read-only probe is disabled by default (Zero-Touch First policy)",
            ),
        };
    }

    // Guard 2: Hardcoded 1-line Read-Only Whitelist (forbid any command override/tampering)
    if let Some(cmd_override) = approval.command_override.as_deref() {
        let trimmed = cmd_override.trim();
        let all_match = !plan.eligible_targets.is_empty()
            && plan
                .eligible_targets
                .iter()
                .all(|t| validate_whitelisted_probe_command(&t.os_type, trimmed));
        if !all_match {
            return Tier4GuardDecision::Denied {
                code: String::from("command_not_whitelisted"),
                reason: String::from(
                    "Only the hardcoded 1-line read-only nvidia-smi query is allowed",
                ),
            };
        }
    }
    for target in &plan.eligible_targets {
        let Some(planned_cmd) = plan.whitelisted_commands.get(&target.vm_name) else {
            return Tier4GuardDecision::Denied {
                code: String::from("command_not_whitelisted"),
                reason: format!("Missing whitelisted command for target '{}'", target.vm_name),
            };
        };
        if !validate_whitelisted_probe_command(&target.os_type, planned_cmd) {
            return Tier4GuardDecision::Denied {
                code: String::from("command_not_whitelisted"),
                reason: format!(
                    "Planned command for '{}' violated read-only whitelist",
                    target.vm_name
                ),
            };
        }
    }

    // Guard 3: Dry-Run Digest Binding (prevent plan drift between preview and approval)
    if approval.dry_run_digest.trim().is_empty()
        || approval.dry_run_digest.trim() != plan.dry_run_digest
    {
        return Tier4GuardDecision::Denied {
            code: String::from("dry_run_digest_mismatch"),
            reason: String::from(
                "Approval dry_run_digest does not match current Dry-Run plan; regenerate Dry-Run preview",
            ),
        };
    }

    // Guard 4: HITL Approval & Distinct Approver != Executor (Constitution Principle 7)
    let req_actor = approval.requested_by.trim();
    let app_actor = approval.approved_by.trim();
    let exec_actor = approval.executor_identity.trim();
    if req_actor.is_empty() || app_actor.is_empty() || exec_actor.is_empty() {
        return Tier4GuardDecision::Denied {
            code: String::from("missing_hitl_identities"),
            reason: String::from(
                "requested_by, approved_by, and executor_identity are all required for HITL audit",
            ),
        };
    }
    if policy.require_distinct_approver && app_actor.eq_ignore_ascii_case(exec_actor) {
        return Tier4GuardDecision::Denied {
            code: String::from("approver_equals_executor"),
            reason: String::from(
                "Human approver identity and executor identity must remain distinct",
            ),
        };
    }

    // Guard 5: Stopped / Deallocated VM Skip
    if plan.eligible_targets.is_empty() && !plan.skipped_stopped_targets.is_empty() {
        return Tier4GuardDecision::SkippedAllStopped {
            skipped_vms: plan.skipped_stopped_targets.clone(),
        };
    }

    // Guard 6: Blast-Radius Cap + Cooldown + 15s Timeout Cap
    if !plan.cooldown_blocked_targets.is_empty() {
        return Tier4GuardDecision::Denied {
            code: String::from("cooldown_active"),
            reason: format!(
                "Cooldown active for VM(s): {}",
                plan.cooldown_blocked_targets.join(", ")
            ),
        };
    }
    let max_blast = policy.max_blast_radius_vms.clamp(1, TIER4_MAX_BLAST_RADIUS_VMS);
    if plan.eligible_targets.len() > max_blast {
        return Tier4GuardDecision::Denied {
            code: String::from("blast_radius_exceeded"),
            reason: format!(
                "Eligible target count {} exceeds safety cap {}",
                plan.eligible_targets.len(),
                max_blast
            ),
        };
    }
    if approval.timeout_secs == 0 || approval.timeout_secs > TIER4_MAX_TIMEOUT_SECS {
        return Tier4GuardDecision::Denied {
            code: String::from("timeout_exceeded"),
            reason: format!(
                "Timeout {}s must be between 1s and {}s",
                approval.timeout_secs, TIER4_MAX_TIMEOUT_SECS
            ),
        };
    }
    if plan.eligible_targets.is_empty() {
        return Tier4GuardDecision::Denied {
            code: String::from("no_eligible_targets"),
            reason: String::from("No eligible running NVIDIA GPU VMs remain in Dry-Run plan"),
        };
    }

    Tier4GuardDecision::Allowed {
        eligible_count: plan.eligible_targets.len(),
        skipped_stopped_count: plan.skipped_stopped_targets.len(),
    }
}

/// Guard 7a: Strictly parses read-only `nvidia-smi --query-gpu=driver_version,name --format=csv,noheader`
/// stdout lines. Rejects control characters, suspicious secret/env leaks, malformed versions,
/// and oversized output; callers MUST discard raw stdout after calling this parser.
pub fn parse_tier4_probe_stdout(raw_stdout: &str) -> Result<Vec<(String, String)>, String> {
    if raw_stdout.len() > 4_096 {
        return Err(String::from("stdout_exceeds_4096_bytes"));
    }
    if raw_stdout
        .bytes()
        .any(|b| b < 0x20 && b != b'\n' && b != b'\r' && b != b'\t')
    {
        return Err(String::from("stdout_contains_control_characters"));
    }
    let low = raw_stdout.to_ascii_lowercase();
    for forbidden in [
        "bearer ",
        "password",
        "secret",
        "-----begin",
        "sas=",
        "sig=",
        "client_secret",
    ] {
        if low.contains(forbidden) {
            return Err(String::from("stdout_rejected_sensitive_pattern"));
        }
    }

    let mut parsed = Vec::new();
    for raw_line in raw_stdout.lines().take(32) {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let mut cols = line.splitn(2, ',');
        let ver_raw = cols.next().unwrap_or("").trim();
        let gpu_raw = cols.next().unwrap_or("").trim();
        let Some(ver) = parse_strict_nvidia_driver_version(ver_raw) else {
            return Err(format!("invalid_driver_version_line: {ver_raw}"));
        };
        if gpu_raw.is_empty() || gpu_raw.len() > 64 {
            return Err(String::from("invalid_gpu_name_length"));
        }
        if !gpu_raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b' ' | b'-' | b'_' | b'.' | b'/'))
        {
            return Err(String::from("invalid_gpu_name_characters"));
        }
        parsed.push((ver, gpu_raw.to_string()));
    }

    if parsed.is_empty() {
        return Err(String::from("no_valid_driver_rows_found"));
    }
    Ok(parsed)
}

/// Guard 7b: Constructs a 2-phase audit record (Phase 1 pre-execution reserve or Phase 2 outcome).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn build_tier4_audit_record(
    phase: Tier4AuditPhase,
    plan: &Tier4ProbeDryRunPlan,
    approval: &Tier4ProbeApprovalRequest,
    decision_code: &str,
    driver_versions_observed: BTreeMap<String, String>,
    timestamp_utc: &str,
) -> Tier4AuditRecord {
    let target_resource_refs: Vec<String> = plan
        .eligible_targets
        .iter()
        .map(|t| t.resource_ref.clone())
        .collect();
    let whitelisted_commands: Vec<String> = plan
        .whitelisted_commands
        .values()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let id_seed = format!(
        "{}:{}:{}:{}",
        plan.dry_run_digest,
        decision_code,
        timestamp_utc,
        approval.approved_by.trim()
    );
    let audit_id = format!("gpu-probe-audit-{}", &sha256_hex(id_seed.as_bytes())[..16]);

    Tier4AuditRecord {
        audit_id,
        phase,
        dry_run_digest: plan.dry_run_digest.clone(),
        requested_by: approval.requested_by.trim().to_string(),
        approved_by: approval.approved_by.trim().to_string(),
        executor_identity: approval.executor_identity.trim().to_string(),
        target_resource_refs,
        whitelisted_commands,
        decision_code: decision_code.to_string(),
        driver_versions_observed,
        raw_stdout_discarded: true,
        read_only: true,
        no_reboot: true,
        no_driver_mutation: true,
        timestamp_utc: timestamp_utc.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_driver_version_parser_accepts_kernel_versions_and_rejects_extensions_and_injection() {
        assert_eq!(
            parse_strict_nvidia_driver_version("550.90.07"),
            Some(String::from("550.90.07"))
        );
        assert_eq!(
            parse_strict_nvidia_driver_version("535.183.01"),
            Some(String::from("535.183.01"))
        );
        assert_eq!(
            parse_strict_nvidia_driver_version("552.86"),
            Some(String::from("552.86"))
        );
        // Reject ARM VM extension handler versions (1.x)
        assert_eq!(parse_strict_nvidia_driver_version("1.9.0"), None);
        assert_eq!(parse_strict_nvidia_driver_version("1.12"), None);
        // Reject IPv4, command injection, and non-driver numbers
        assert_eq!(parse_strict_nvidia_driver_version("192.168.1.1"), None);
        assert_eq!(parse_strict_nvidia_driver_version("550.90.07; rm -rf /"), None);
        assert_eq!(parse_strict_nvidia_driver_version("2025.01.01"), None);
    }

    #[test]
    fn tier0_defender_arg_extractor_reads_driver_version_zero_touch() {
        let rows = vec![json!({
            "id": "/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.Security/assessments/a1/subAssessments/s1",
            "properties": {
                "displayName": "NVIDIA Display Driver",
                "resourceDetails": {
                    "Id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-01"
                },
                "additionalData": {
                    "softwareVendor": "NVIDIA",
                    "softwareName": "nvidia-driver-550",
                    "softwareVersion": "550.90.07"
                }
            }
        })];
        let obs = extract_gpu_driver_from_defender_arg_rows(&rows, "2026-12-17T00:00:00Z");
        assert_eq!(obs.len(), 1);
        assert_eq!(obs[0].vm_name, "vm-h100-01");
        assert_eq!(obs[0].driver_version.as_deref(), Some("550.90.07"));
        assert_eq!(obs[0].source_tier, GpuDriverSourceTier::Tier0DefenderArg);
        assert!(obs[0].read_only);
        assert!(!obs[0].vm_touched);
    }

    #[test]
    fn tier1_log_analytics_extractor_parses_nvrm_syslog_and_configuration_data() {
        let payload = json!({
            "tables": [{
                "name": "PrimaryResult",
                "columns": [
                    { "name": "TimeGenerated", "type": "datetime" },
                    { "name": "Computer", "type": "string" },
                    { "name": "ResourceId", "type": "string" },
                    { "name": "SourceTable", "type": "string" },
                    { "name": "RawText", "type": "string" }
                ],
                "rows": [
                    [
                        "2026-12-17T00:05:00Z",
                        "vm-h100-02",
                        "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-02",
                        "Syslog",
                        "NVRM: loading NVIDIA UNIX x86_64 Kernel Module  550.127.05  Tue Oct 1 00:00:00 UTC 2025"
                    ]
                ]
            }]
        });
        let obs = extract_gpu_driver_from_log_analytics_tables(&payload, "2026-12-17T00:10:00Z");
        assert_eq!(obs.len(), 1);
        assert_eq!(obs[0].vm_name, "vm-h100-02");
        assert_eq!(obs[0].driver_version.as_deref(), Some("550.127.05"));
        assert_eq!(obs[0].source_tier, GpuDriverSourceTier::Tier1LogAnalytics);
        assert!(!obs[0].vm_touched);
    }

    #[test]
    fn tier2_dcgm_prometheus_extractor_reads_driver_label() {
        let metrics = r#"
# HELP DCGM_FI_DEV_GPU_UTIL GPU utilization (in %).
DCGM_FI_DEV_GPU_UTIL{gpu="0",UUID="GPU-1234",device="nvidia0",modelName="NVIDIA H100 80GB HBM3",Driver="550.90.07"} 42
"#;
        let obs = extract_gpu_driver_from_dcgm_metrics(
            metrics,
            "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-01",
            "vm-h100-01",
            "2026-12-17T00:00:00Z",
        );
        assert_eq!(obs.len(), 1);
        assert_eq!(obs[0].driver_version.as_deref(), Some("550.90.07"));
        assert_eq!(obs[0].gpu_model.as_deref(), Some("NVIDIA H100 80GB HBM3"));
        assert_eq!(obs[0].source_tier, GpuDriverSourceTier::Tier2DcgmPrometheus);
    }

    #[test]
    fn tier3_arm_extension_is_signal_only_and_never_certifies_patched() {
        let arm_doc = json!({
            "name": "vm-h100-03",
            "resources": [{
                "name": "NvidiaGpuDriverLinux",
                "type": "Microsoft.Compute/virtualMachines/extensions",
                "properties": {
                    "type": "NvidiaGpuDriverLinux",
                    "typeHandlerVersion": "1.12"
                }
            }]
        });
        let obs_opt = extract_gpu_extension_signal_from_arm_doc(
            &arm_doc,
            "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachines/vm-h100-03",
            "vm-h100-03",
            "2026-12-17T00:00:00Z",
        );
        assert!(obs_opt.is_some());
        let Some(obs) = obs_opt else { return };
        assert!(obs.driver_version.is_none());
        assert_eq!(obs.extension_version.as_deref(), Some("1.12"));

        let merged = merge_gpu_driver_observations(&[obs], DEFAULT_OBSERVATION_TTL_SECS);
        assert!(merged.primary_driver_version.is_none());
        assert!(merged.extension_signal_only);
        assert_eq!(merged.extension_version.as_deref(), Some("1.12"));
        assert_eq!(
            classify_driver_epistemic_state(&merged, 0, 5),
            GpuDriverEpistemicState::Unmeasured
        );
    }

    #[test]
    fn multi_source_version_mismatch_fails_closed_to_conflicting_evidence() {
        let obs_dcgm = GpuDriverObservation {
            resource_ref: String::from("/subs/s/vms/h100"),
            vm_name: String::from("h100"),
            driver_version: Some(String::from("550.127.05")),
            cuda_version: Some(String::from("12.4")),
            extension_version: None,
            gpu_model: Some(String::from("NVIDIA H100")),
            source_tier: GpuDriverSourceTier::Tier2DcgmPrometheus,
            source_provider: String::from("dcgm_exporter"),
            observed_at: String::from("2026-12-17T00:00:00Z"),
            age_seconds: 120,
            freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
            read_only: true,
            vm_touched: false,
            provenance_summary: String::from("dcgm"),
        };
        let obs_defender = GpuDriverObservation {
            driver_version: Some(String::from("550.54.15")),
            source_tier: GpuDriverSourceTier::Tier0DefenderArg,
            source_provider: String::from("defender_for_cloud"),
            ..obs_dcgm.clone()
        };
        let merged =
            merge_gpu_driver_observations(&[obs_dcgm, obs_defender], DEFAULT_OBSERVATION_TTL_SECS);
        assert_eq!(merged.epistemic_state, GpuDriverEpistemicState::ConflictingEvidence);
        assert!(merged.primary_driver_version.is_none());
        assert_eq!(merged.conflicting_sources.len(), 2);
        assert_eq!(
            classify_driver_epistemic_state(&merged, 0, 10),
            GpuDriverEpistemicState::ConflictingEvidence
        );
    }

    #[test]
    fn stale_observation_beyond_ttl_classifies_as_stale_evidence() {
        let obs = GpuDriverObservation {
            resource_ref: String::from("/subs/s/vms/h100"),
            vm_name: String::from("h100"),
            driver_version: Some(String::from("550.90.07")),
            cuda_version: None,
            extension_version: None,
            gpu_model: None,
            source_tier: GpuDriverSourceTier::Tier0DefenderArg,
            source_provider: String::from("defender_for_cloud"),
            observed_at: String::from("2026-12-15T00:00:00Z"),
            age_seconds: DEFAULT_OBSERVATION_TTL_SECS + 600,
            freshness_ttl_seconds: DEFAULT_OBSERVATION_TTL_SECS,
            read_only: true,
            vm_touched: false,
            provenance_summary: String::from("stale"),
        };
        let merged = merge_gpu_driver_observations(&[obs], DEFAULT_OBSERVATION_TTL_SECS);
        assert_eq!(merged.epistemic_state, GpuDriverEpistemicState::StaleEvidence);
        assert!(merged.primary_driver_version.is_none());
        assert_eq!(
            classify_driver_epistemic_state(&merged, 0, 5),
            GpuDriverEpistemicState::StaleEvidence
        );
    }

    #[test]
    fn tier4_enforces_all_seven_safety_guards() {
        let running_target = Tier4ProbeTarget {
            resource_ref: String::from("/subs/s/rg/r/vms/h100-01"),
            vm_name: String::from("h100-01"),
            os_type: String::from("Linux"),
            power_state: String::from("PowerState/running"),
            last_probe_age_secs: None,
        };
        let stopped_target = Tier4ProbeTarget {
            resource_ref: String::from("/subs/s/rg/r/vms/h100-stopped"),
            vm_name: String::from("h100-stopped"),
            os_type: String::from("Linux"),
            power_state: String::from("PowerState/deallocated"),
            last_probe_age_secs: None,
        };

        // Guard 1: Default policy MUST have opt_in_enabled == false
        let default_policy = Tier4ProbePolicy::default();
        assert!(!default_policy.opt_in_enabled);
        let plan_off = build_tier4_dry_run_plan(
            &default_policy,
            &[running_target.clone(), stopped_target.clone()],
            Some(10),
        );
        assert!(!plan_off.ready_for_approval);
        assert_eq!(plan_off.skipped_stopped_targets, vec!["h100-stopped"]);

        let approval_base = Tier4ProbeApprovalRequest {
            dry_run_digest: plan_off.dry_run_digest.clone(),
            requested_by: String::from("ops-user@example.com"),
            approved_by: String::from("sec-approver@example.com"),
            executor_identity: String::from("fdai-probe-executor"),
            approval_reason: String::from("Verify H100 driver branch"),
            command_override: None,
            timeout_secs: 10,
        };
        assert!(matches!(
            evaluate_tier4_probe_guards(&default_policy, &plan_off, &approval_base),
            Tier4GuardDecision::Denied { code, .. } if code == "opt_in_disabled"
        ));

        // Enable Opt-In explicitly
        let enabled_policy = Tier4ProbePolicy {
            opt_in_enabled: true,
            ..Tier4ProbePolicy::default()
        };
        let plan_on = build_tier4_dry_run_plan(
            &enabled_policy,
            &[running_target.clone(), stopped_target.clone()],
            Some(10),
        );
        assert!(plan_on.ready_for_approval);
        assert_eq!(plan_on.eligible_targets.len(), 1);
        assert_eq!(plan_on.skipped_stopped_targets, vec!["h100-stopped"]);

        // Guard 2: Whitelist tamper rejected
        let mut tampered = approval_base.clone();
        tampered.dry_run_digest = plan_on.dry_run_digest.clone();
        tampered.command_override = Some(String::from("nvidia-smi && reboot"));
        assert!(matches!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_on, &tampered),
            Tier4GuardDecision::Denied { code, .. } if code == "command_not_whitelisted"
        ));

        // Guard 3: Dry-run digest drift rejected
        let mut wrong_digest = approval_base.clone();
        wrong_digest.dry_run_digest = String::from("sha256:stale");
        assert!(matches!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_on, &wrong_digest),
            Tier4GuardDecision::Denied { code, .. } if code == "dry_run_digest_mismatch"
        ));

        // Guard 4: Approver == Executor rejected
        let mut self_exec = approval_base.clone();
        self_exec.dry_run_digest = plan_on.dry_run_digest.clone();
        self_exec.executor_identity = self_exec.approved_by.clone();
        assert!(matches!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_on, &self_exec),
            Tier4GuardDecision::Denied { code, .. } if code == "approver_equals_executor"
        ));

        // Guard 5: All stopped VMs skipped safely without waking
        let plan_stopped = build_tier4_dry_run_plan(&enabled_policy, &[stopped_target], Some(10));
        let mut approval_stopped = approval_base.clone();
        approval_stopped.dry_run_digest = plan_stopped.dry_run_digest.clone();
        assert!(matches!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_stopped, &approval_stopped),
            Tier4GuardDecision::SkippedAllStopped { .. }
        ));

        // Guard 6a: Timeout > 15s rejected
        let mut bad_timeout = approval_base.clone();
        bad_timeout.dry_run_digest = plan_on.dry_run_digest.clone();
        bad_timeout.timeout_secs = 30;
        assert!(matches!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_on, &bad_timeout),
            Tier4GuardDecision::Denied { code, .. } if code == "timeout_exceeded"
        ));

        // Guard 6b: Cooldown < 1h rejected
        let mut recent_target = running_target.clone();
        recent_target.last_probe_age_secs = Some(600);
        let plan_cd = build_tier4_dry_run_plan(&enabled_policy, &[recent_target], Some(10));
        let mut app_cd = approval_base.clone();
        app_cd.dry_run_digest = plan_cd.dry_run_digest.clone();
        assert!(matches!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_cd, &app_cd),
            Tier4GuardDecision::Denied { code, .. } if code == "cooldown_active"
        ));

        // Guard 6c: Blast radius > 5 rejected
        let six_targets: Vec<Tier4ProbeTarget> = (0..6)
            .map(|i| Tier4ProbeTarget {
                resource_ref: format!("/subs/s/rg/r/vms/h100-{i}"),
                vm_name: format!("h100-{i}"),
                os_type: String::from("Linux"),
                power_state: String::from("PowerState/running"),
                last_probe_age_secs: None,
            })
            .collect();
        let plan_blast = build_tier4_dry_run_plan(&enabled_policy, &six_targets, Some(10));
        let mut app_blast = approval_base.clone();
        app_blast.dry_run_digest = plan_blast.dry_run_digest.clone();
        assert!(matches!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_blast, &app_blast),
            Tier4GuardDecision::Denied { code, .. } if code == "blast_radius_exceeded"
        ));

        // All 7 guards pass when properly approved
        let mut valid_approval = approval_base;
        valid_approval.dry_run_digest = plan_on.dry_run_digest.clone();
        assert_eq!(
            evaluate_tier4_probe_guards(&enabled_policy, &plan_on, &valid_approval),
            Tier4GuardDecision::Allowed {
                eligible_count: 1,
                skipped_stopped_count: 1,
            }
        );

        // Guard 7: Strict stdout sanitization & 2-phase audit
        assert_eq!(
            parse_tier4_probe_stdout("550.90.07, NVIDIA H100 80GB HBM3\n"),
            Ok(vec![(
                String::from("550.90.07"),
                String::from("NVIDIA H100 80GB HBM3")
            )])
        );
        assert!(parse_tier4_probe_stdout("550.90.07, NVIDIA H100\x00evil").is_err());
        assert!(parse_tier4_probe_stdout("Bearer eyJhbGciOi...").is_err());

        let mut observed = BTreeMap::new();
        observed.insert(String::from("h100-01"), String::from("550.90.07"));
        let audit = build_tier4_audit_record(
            Tier4AuditPhase::Phase2CompletedVerified,
            &plan_on,
            &valid_approval,
            "allowed",
            observed,
            "2026-12-17T00:15:00Z",
        );
        assert!(audit.raw_stdout_discarded);
        assert!(audit.read_only);
        assert!(audit.no_reboot);
        assert!(audit.no_driver_mutation);
    }
}
