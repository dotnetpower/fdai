//! Official NVIDIA GPU Display Driver CVE Feed (NVD API v2.0) & Azure NVIDIA GPU VM Crosswalk.
//!
//! Responsibilities:
//! 1. Bounded, SSRF-guarded synchronization of official NVIDIA GPU Display Driver CVEs from
//!    NIST NVD REST API v2.0 (`services.nvd.nist.gov`) without fabricating data offline.
//! 2. Deterministic CPE platform/version-range extraction and NVIDIA driver branch comparison.
//! 3. Ontology-grounded Azure NVIDIA GPU VM (`Standard_NC/ND/NV*`, excluding AMD GPU SKUs) and
//!    AKS NVIDIA GPU node-pool detection for CVE scope evaluation (`not_in_scope` vs candidate).
//! 4. Operations GPU monitoring (`/api/v1/operations/gpu`) driver CVE summary enrichment.

use super::live_cve_feed::{
    fetch_allowlisted_feed_text_with_headers, is_valid_cve_id, LiveCveDeltaEntry,
};
use super::{
    encode_query_component, is_compute_vm_resource_type, EffectiveCveCatalog,
    GovernanceOntologyIndex, ObservedOntologyResource,
};
use serde_json::{json, Value};
use std::collections::HashSet;

pub const NVD_CVE_API_BASE_URL: &str = "https://services.nvd.nist.gov/rest/json/cves/2.0";
pub const NVIDIA_GPU_CPE_MATCH: &str = "cpe:2.3:*:nvidia:gpu_display_driver";
pub const NVIDIA_GPU_SOURCE_FEED: &str = "nvd_nvidia_gpu";
pub const MAX_NVIDIA_NVD_PAGES: usize = 3;
pub const NVD_NVIDIA_RESULTS_PER_PAGE: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct NvdNvidiaPage {
    pub total_results: usize,
    pub results_per_page: usize,
    pub start_index: usize,
    pub entries: Vec<LiveCveDeltaEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NvidiaAdvisoryOs {
    Any,
    LinuxOnly,
    WindowsOnly,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectedNvidiaGpuVm {
    pub gpu_family: &'static str,
    pub vm_size: String,
    pub os_label: &'static str,
    pub is_aks_gpu_pool: bool,
    pub pool_name: Option<String>,
}

/// Builds a bounded NVD API v2.0 query URL targeting official NVIDIA GPU Display Driver CVEs.
#[must_use]
pub fn build_nvd_nvidia_gpu_url(base_url: &str, start_index: usize, results_per_page: usize) -> String {
    let sep = if base_url.contains('?') { '&' } else { '?' };
    let cpe = encode_query_component(NVIDIA_GPU_CPE_MATCH);
    format!(
        "{base_url}{sep}virtualMatchString={cpe}&resultsPerPage={results_per_page}&startIndex={start_index}"
    )
}

/// Fetches official NVIDIA GPU Display Driver CVEs from NVD API v2.0 with bounded pagination.
///
/// When `totalResults` exceeds one page, fetches the newest trailing pages first so recent
/// NVIDIA GPU driver vulnerabilities are always prioritized within the bounded page budget.
pub async fn fetch_nvd_nvidia_gpu_cves(
    nvd_base_url: &str,
    allow_loopback_test: bool,
) -> (Vec<LiveCveDeltaEntry>, Vec<String>) {
    let mut entries: Vec<LiveCveDeltaEntry> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    let api_key = fdai_contracts::runtime_settings::var("NVD_API_KEY")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let mut extra_headers: Vec<(&str, String)> = Vec::new();
    if let Some(key) = api_key {
        extra_headers.push(("apiKey", key));
    }

    let first_url = build_nvd_nvidia_gpu_url(nvd_base_url, 0, NVD_NVIDIA_RESULTS_PER_PAGE);
    let first_page = match fetch_allowlisted_feed_text_with_headers(
        &first_url,
        allow_loopback_test,
        &extra_headers,
    )
    .await
    {
        Ok(raw) => match parse_nvd_nvidia_gpu_page(&raw) {
            Ok(page) => page,
            Err(err) => {
                errors.push(format!("nvd_nvidia_page_1:{err}"));
                return (entries, errors);
            }
        },
        Err(err) => {
            errors.push(format!("nvd_nvidia_page_1:{err}"));
            return (entries, errors);
        }
    };

    let total_results = first_page.total_results;
    let page_size = first_page
        .results_per_page
        .max(1)
        .min(NVD_NVIDIA_RESULTS_PER_PAGE);

    if total_results <= page_size {
        for item in first_page.entries {
            if seen.insert(item.cve_id.clone()) {
                entries.push(item);
            }
        }
        return (entries, errors);
    }

    // Prioritize the newest trailing pages when totalResults > page_size so the latest
    // NVIDIA GPU driver bulletins are never truncated by the page cap.
    let mut trailing_starts: Vec<usize> = Vec::new();
    let mut cursor = total_results;
    while trailing_starts.len() < MAX_NVIDIA_NVD_PAGES.saturating_sub(1) && cursor > page_size {
        let next_start = cursor.saturating_sub(page_size);
        if next_start == 0 {
            break;
        }
        trailing_starts.push(next_start);
        cursor = next_start;
    }

    for (idx, start_idx) in trailing_starts.into_iter().enumerate() {
        let page_url = build_nvd_nvidia_gpu_url(nvd_base_url, start_idx, page_size);
        match fetch_allowlisted_feed_text_with_headers(
            &page_url,
            allow_loopback_test,
            &extra_headers,
        )
        .await
        {
            Ok(raw) => match parse_nvd_nvidia_gpu_page(&raw) {
                Ok(page) => {
                    for item in page.entries {
                        if seen.insert(item.cve_id.clone()) {
                            entries.push(item);
                        }
                    }
                }
                Err(err) => {
                    errors.push(format!("nvd_nvidia_page_{}:{err}", idx + 2));
                    break;
                }
            },
            Err(err) => {
                errors.push(format!("nvd_nvidia_page_{}:{err}", idx + 2));
                break;
            }
        }
    }

    // Keep first-page entries as fallback/supplement after newest trailing pages.
    for item in first_page.entries {
        if seen.insert(item.cve_id.clone()) {
            entries.push(item);
        }
    }

    (entries, errors)
}

/// Parses one NVD REST API v2.0 JSON page into normalized `LiveCveDeltaEntry` records.
pub fn parse_nvd_nvidia_gpu_page(raw_json: &str) -> Result<NvdNvidiaPage, String> {
    let parsed: Value =
        serde_json::from_str(raw_json).map_err(|e| format!("nvd_nvidia_json_parse_error:{e}"))?;
    let total_results = parsed
        .get("totalResults")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let results_per_page = parsed
        .get("resultsPerPage")
        .and_then(Value::as_u64)
        .unwrap_or(NVD_NVIDIA_RESULTS_PER_PAGE as u64) as usize;
    let start_index = parsed
        .get("startIndex")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;

    let rows = parsed
        .get("vulnerabilities")
        .and_then(Value::as_array)
        .ok_or_else(|| String::from("nvd_nvidia_missing_vulnerabilities"))?;

    let mut entries = Vec::with_capacity(rows.len());
    for wrapper in rows {
        let Some(cve) = wrapper.get("cve").and_then(Value::as_object) else {
            continue;
        };
        let status = cve
            .get("vulnStatus")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if status.eq_ignore_ascii_case("Rejected") {
            continue;
        }
        let cve_id = cve
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        if !is_valid_cve_id(&cve_id) {
            continue;
        }

        let description = extract_nvd_english_description(cve);
        let (cvss_base_score, severity, cvss_vector) = extract_nvd_cvss(cve);
        let (platforms, fixed_versions, affected_nvidia_product) =
            extract_nvd_nvidia_cpe_details(cve, &description);
        let primary_product_name = format_nvidia_product_name(
            affected_nvidia_product.as_deref(),
            &platforms,
        );
        let title = build_nvidia_cve_title(&primary_product_name, &description, &cve_id);
        let source_url = extract_nvidia_advisory_url(cve, &cve_id);
        let tracking_id = extract_nvidia_bulletin_tracking_id(&source_url)
            .unwrap_or_else(|| format!("NVD-NVIDIA-{}", cve_id.trim_start_matches("CVE-")));
        let release_date = cve
            .get("published")
            .and_then(Value::as_str)
            .or_else(|| cve.get("lastModified").and_then(Value::as_str))
            .unwrap_or("")
            .trim()
            .to_string();
        let cwes = extract_nvd_cwes(cve);
        let remediation_summary = build_nvidia_remediation_summary(&primary_product_name, &fixed_versions);

        entries.push(LiveCveDeltaEntry {
            cve_id,
            tracking_id,
            title,
            severity,
            cvss_base_score,
            cvss_temporal_score: 0.0,
            cvss_vector,
            exploit_status: String::from("unproven"),
            publicly_disclosed: true,
            release_date,
            source_url,
            primary_product_name,
            remediation_summary,
            cisa_kev: false,
            kev_due_date: None,
            source_feed: String::from(NVIDIA_GPU_SOURCE_FEED),
            cwes,
        });
    }

    Ok(NvdNvidiaPage {
        total_results,
        results_per_page,
        start_index,
        entries,
    })
}

fn extract_nvd_english_description(cve: &serde_json::Map<String, Value>) -> String {
    let Some(descs) = cve.get("descriptions").and_then(Value::as_array) else {
        return String::new();
    };
    let mut fallback = String::new();
    for d in descs {
        let lang = d.get("lang").and_then(Value::as_str).unwrap_or("");
        let val = d.get("value").and_then(Value::as_str).unwrap_or("").trim();
        if val.is_empty() {
            continue;
        }
        if lang.eq_ignore_ascii_case("en") {
            return val.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        if fallback.is_empty() {
            fallback = val.split_whitespace().collect::<Vec<_>>().join(" ");
        }
    }
    fallback
}

fn extract_nvd_cvss(cve: &serde_json::Map<String, Value>) -> (f64, String, String) {
    let Some(metrics) = cve.get("metrics").and_then(Value::as_object) else {
        return (0.0, String::from("medium"), String::new());
    };
    for key in ["cvssMetricV31", "cvssMetricV30", "cvssMetricV40", "cvssMetricV2"] {
        let Some(arr) = metrics.get(key).and_then(Value::as_array) else {
            continue;
        };
        let selected = arr
            .iter()
            .find(|m| m.get("type").and_then(Value::as_str) == Some("Primary"))
            .or_else(|| arr.first());
        let Some(metric) = selected else {
            continue;
        };
        let data = metric.get("cvssData").and_then(Value::as_object);
        let score = data
            .and_then(|d| d.get("baseScore"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
            .clamp(0.0, 10.0);
        let raw_sev = data
            .and_then(|d| d.get("baseSeverity"))
            .and_then(Value::as_str)
            .or_else(|| metric.get("baseSeverity").and_then(Value::as_str))
            .unwrap_or("");
        let severity = normalize_nvd_severity(raw_sev, score);
        let vector = data
            .and_then(|d| d.get("vectorString"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        return (score, severity, vector);
    }
    (0.0, String::from("medium"), String::new())
}

fn normalize_nvd_severity(raw: &str, score: f64) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => String::from("critical"),
        "high" | "important" => String::from("high"),
        "medium" | "moderate" => String::from("medium"),
        "low" => String::from("low"),
        _ => {
            if score >= 9.0 {
                String::from("critical")
            } else if score >= 7.0 {
                String::from("high")
            } else if score >= 4.0 {
                String::from("medium")
            } else {
                String::from("low")
            }
        }
    }
}

fn extract_nvd_nvidia_cpe_details(
    cve: &serde_json::Map<String, Value>,
    description: &str,
) -> (Vec<&'static str>, Vec<String>, Option<String>) {
    let mut has_linux = false;
    let mut has_windows = false;
    let mut has_vgpu = false;
    let mut fixed_versions: Vec<String> = Vec::new();
    let mut seen_versions: HashSet<String> = HashSet::new();
    let mut product_name: Option<String> = None;

    if let Some(configs) = cve.get("configurations").and_then(Value::as_array) {
        for cfg in configs {
            let Some(nodes) = cfg.get("nodes").and_then(Value::as_array) else {
                continue;
            };
            for node in nodes {
                let Some(matches) = node.get("cpeMatch").and_then(Value::as_array) else {
                    continue;
                };
                for cm in matches {
                    let crit = cm
                        .get("criteria")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if crit.contains(":linux:linux_kernel:") || crit.contains(":linux:") {
                        has_linux = true;
                    }
                    if crit.contains(":microsoft:windows") || crit.contains(":windows:") {
                        has_windows = true;
                    }
                    if crit.contains(":nvidia:vgpu") || crit.contains(":nvidia:virtual_gpu") {
                        has_vgpu = true;
                    }
                    if crit.contains(":nvidia:") {
                        if product_name.is_none() {
                            if crit.contains("gpu_display_driver") {
                                product_name = Some(String::from("NVIDIA GPU Display Driver"));
                            } else if crit.contains("virtual_gpu") || crit.contains("vgpu") {
                                product_name = Some(String::from("NVIDIA vGPU Software"));
                            } else if crit.contains("datacenter_gpu_manager") {
                                product_name = Some(String::from("NVIDIA DCGM"));
                            } else if crit.contains("cuda") {
                                product_name = Some(String::from("NVIDIA CUDA Toolkit"));
                            }
                        }
                        if let Some(ver) = cm
                            .get("versionEndExcluding")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|v| parse_nvidia_driver_version(v).is_some())
                        {
                            let tag = format!(">= {ver}");
                            if seen_versions.insert(tag.clone()) && fixed_versions.len() < 6 {
                                fixed_versions.push(tag);
                            }
                        } else if let Some(ver) = cm
                            .get("versionEndIncluding")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|v| parse_nvidia_driver_version(v).is_some())
                        {
                            let tag = format!("> {ver}");
                            if seen_versions.insert(tag.clone()) && fixed_versions.len() < 6 {
                                fixed_versions.push(tag);
                            }
                        }
                    }
                }
            }
        }
    }

    let desc_low = description.to_ascii_lowercase();
    if !has_linux && desc_low.contains("linux") {
        has_linux = true;
    }
    if !has_windows && desc_low.contains("windows") {
        has_windows = true;
    }
    if !has_vgpu && desc_low.contains("vgpu") {
        has_vgpu = true;
    }

    let mut platforms = Vec::new();
    if has_linux {
        platforms.push("Linux");
    }
    if has_windows {
        platforms.push("Windows");
    }
    if has_vgpu && !has_linux && !has_windows {
        platforms.push("vGPU");
    }

    (platforms, fixed_versions, product_name)
}

fn format_nvidia_product_name(base: Option<&str>, platforms: &[&str]) -> String {
    let name = base.unwrap_or("NVIDIA GPU Display Driver");
    if platforms.is_empty() {
        name.to_string()
    } else {
        format!("{name} ({})", platforms.join(" / "))
    }
}

fn build_nvidia_cve_title(primary_product: &str, description: &str, cve_id: &str) -> String {
    let trimmed = description.trim();
    if trimmed.is_empty() {
        return format!("{primary_product} Vulnerability ({cve_id})");
    }
    let first_sentence = trimmed
        .split(". ")
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches('.');
    let clipped: String = first_sentence.chars().take(160).collect();
    if clipped.to_ascii_lowercase().contains("nvidia") {
        clipped
    } else {
        format!("{primary_product}: {clipped}")
    }
}

fn extract_nvidia_advisory_url(cve: &serde_json::Map<String, Value>, cve_id: &str) -> String {
    if let Some(refs) = cve.get("references").and_then(Value::as_array) {
        for r in refs {
            let Some(url) = r.get("url").and_then(Value::as_str).map(str::trim) else {
                continue;
            };
            let low = url.to_ascii_lowercase();
            if low.starts_with("https://")
                && (low.contains("nvidia.custhelp.com") || low.contains("www.nvidia.com/"))
            {
                return url.to_string();
            }
        }
    }
    format!("https://nvd.nist.gov/vuln/detail/{cve_id}")
}

fn extract_nvidia_bulletin_tracking_id(url: &str) -> Option<String> {
    let marker = "/a_id/";
    let pos = url.find(marker)?;
    let rest = &url[pos + marker.len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        None
    } else {
        Some(format!("NVIDIA-PSIRT-{digits}"))
    }
}

fn extract_nvd_cwes(cve: &serde_json::Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    let Some(weaknesses) = cve.get("weaknesses").and_then(Value::as_array) else {
        return out;
    };
    for w in weaknesses {
        let Some(descs) = w.get("description").and_then(Value::as_array) else {
            continue;
        };
        for d in descs {
            let val = d.get("value").and_then(Value::as_str).unwrap_or("").trim();
            if val.starts_with("CWE-") && !out.iter().any(|x| x == val) && out.len() < 6 {
                out.push(val.to_string());
            }
        }
    }
    out
}

fn build_nvidia_remediation_summary(primary_product: &str, fixed_versions: &[String]) -> String {
    if fixed_versions.is_empty() {
        format!(
            "Upgrade {primary_product} to the latest patched driver branch referenced in the official NVIDIA Security Bulletin and verify via nvidia-smi."
        )
    } else {
        format!(
            "Upgrade {primary_product} to a patched driver release ({}) per the official NVIDIA Security Bulletin and verify via nvidia-smi.",
            fixed_versions.join(", ")
        )
    }
}

/// Parses an NVIDIA GPU driver version string (e.g. `550.144.03`, `560.94`) into numeric segments.
#[must_use]
pub fn parse_nvidia_driver_version(raw: &str) -> Option<Vec<u32>> {
    let trimmed = raw.trim().trim_start_matches('v').trim_start_matches('V');
    if trimmed.is_empty() || trimmed.len() > 32 {
        return None;
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() < 2 || parts.len() > 4 {
        return None;
    }
    let mut nums = Vec::with_capacity(parts.len());
    for p in parts {
        if p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        nums.push(p.parse::<u32>().ok()?);
    }
    // NVIDIA GPU display driver major branches are 3-digit numbers (e.g. 390..999).
    if nums[0] < 300 || nums[0] > 999 {
        return None;
    }
    Some(nums)
}

/// Compares an observed NVIDIA GPU driver version against fixed release thresholds extracted
/// from a remediation summary (e.g. `(>= 550.144.03, >= 570.86.15)`).
///
/// Fail-closed behavior:
/// - Returns `Some(true)` only when the observed driver shares a major branch with a listed
///   fixed version and is strictly older than that threshold.
/// - Returns `Some(false)` when the observed driver shares a major branch and meets/exceeds
///   the fixed version.
/// - Returns `None` when the observed version or fixed branch cannot be matched conclusively.
#[must_use]
pub fn nvidia_driver_version_affected(
    observed_version: &str,
    remediation_summary: &str,
) -> Option<bool> {
    let obs = parse_nvidia_driver_version(observed_version)?;
    let obs_branch = obs[0];

    let mut matched_branch_thresholds: Vec<(bool, Vec<u32>)> = Vec::new();
    let tokens: Vec<&str> = remediation_summary
        .split(|c: char| matches!(c, ',' | '(' | ')' | ';' | '\n'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();

    for tok in tokens {
        let (strict_gt, ver_str) = if let Some(rest) = tok.strip_prefix(">=") {
            (false, rest.trim())
        } else if let Some(rest) = tok.strip_prefix('>') {
            (true, rest.trim())
        } else {
            continue;
        };
        let ver_token = ver_str.split_whitespace().next().unwrap_or("");
        if let Some(parsed) = parse_nvidia_driver_version(ver_token) {
            if parsed[0] == obs_branch {
                matched_branch_thresholds.push((strict_gt, parsed));
            }
        }
    }

    if matched_branch_thresholds.is_empty() {
        return None;
    }

    let mut vulnerable = false;
    for (strict_gt, threshold) in matched_branch_thresholds {
        let cmp = compare_version_segments(&obs, &threshold);
        let is_vuln = if strict_gt {
            cmp != std::cmp::Ordering::Greater
        } else {
            cmp == std::cmp::Ordering::Less
        };
        if is_vuln {
            vulnerable = true;
            break;
        }
    }
    Some(vulnerable)
}

fn compare_version_segments(a: &[u32], b: &[u32]) -> std::cmp::Ordering {
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let av = *a.get(i).unwrap_or(&0);
        let bv = *b.get(i).unwrap_or(&0);
        match av.cmp(&bv) {
            std::cmp::Ordering::Equal => continue,
            ord => return ord,
        }
    }
    std::cmp::Ordering::Equal
}

/// Returns `true` when an advisory targets NVIDIA GPU drivers or NVIDIA GPU software stacks.
#[must_use]
pub fn is_nvidia_gpu_driver_advisory(
    primary_product: &str,
    title: &str,
    source_feed: Option<&str>,
) -> bool {
    if source_feed == Some(NVIDIA_GPU_SOURCE_FEED) {
        return true;
    }
    let hay = format!("{primary_product} {title}").to_ascii_lowercase();
    if !hay.contains("nvidia") {
        return false;
    }
    hay.contains("gpu")
        || hay.contains("display driver")
        || hay.contains("vgpu")
        || hay.contains("geforce")
        || hay.contains("quadro")
        || hay.contains("tesla")
        || hay.contains("cuda")
        || hay.contains("dcgm")
}

/// Determines whether an NVIDIA GPU advisory targets Linux only, Windows only, or both.
#[must_use]
pub fn classify_nvidia_advisory_os(primary_product: &str, title: &str) -> NvidiaAdvisoryOs {
    let hay = format!("{primary_product} {title}").to_ascii_lowercase();
    let has_linux = hay.contains("linux");
    let has_windows = hay.contains("windows");
    match (has_linux, has_windows) {
        (true, false) => NvidiaAdvisoryOs::LinuxOnly,
        (false, true) => NvidiaAdvisoryOs::WindowsOnly,
        _ => NvidiaAdvisoryOs::Any,
    }
}

/// Maps an Azure VM size SKU to its NVIDIA GPU family, returning `None` for non-GPU and AMD GPU SKUs.
#[must_use]
pub fn infer_azure_nvidia_gpu_family(vm_size: &str) -> Option<&'static str> {
    let up = vm_size.trim().to_ascii_uppercase();
    let is_n_series = up.starts_with("STANDARD_NC")
        || up.starts_with("STANDARD_ND")
        || up.starts_with("STANDARD_NV")
        || up.starts_with("STANDARD_NG");
    if !is_n_series {
        return None;
    }
    // Explicitly exclude AMD GPU N-series VM SKUs (MI300/MI325/MI355, Radeon V710/V620, NVv4 MI25).
    if up.contains("MI300")
        || up.contains("MI325")
        || up.contains("MI355")
        || up.contains("V710")
        || up.contains("V620")
        || (up.starts_with("STANDARD_NV") && up.contains("AS_V4"))
    {
        return None;
    }
    let family = if up.contains("GB300") {
        "NVIDIA GB300"
    } else if up.contains("GB200") {
        "NVIDIA GB200"
    } else if up.contains("B200") {
        "NVIDIA B200"
    } else if up.contains("B100") {
        "NVIDIA B100"
    } else if up.contains("H200") {
        "NVIDIA H200"
    } else if up.contains("H100") {
        "NVIDIA H100"
    } else if up.contains("A100") {
        "NVIDIA A100"
    } else if up.contains("A10G") {
        "NVIDIA A10G"
    } else if up.contains("A10") {
        "NVIDIA A10"
    } else if up.contains("L40S") {
        "NVIDIA L40S"
    } else if up.contains("T4") {
        "NVIDIA T4"
    } else if up.contains("V100")
        || up.contains("NC6S_V3")
        || up.contains("NC12S_V3")
        || up.contains("NC24S_V3")
        || up.contains("NC24RS_V3")
    {
        "NVIDIA V100"
    } else if up.contains("P100") || up.contains("ND6S") || up.contains("ND12S") || up.contains("ND24") {
        "NVIDIA P100"
    } else if up.contains("P40") || up.contains("NC6S_V2") || up.contains("NC12S_V2") || up.contains("NC24S_V2") {
        "NVIDIA P40"
    } else if up.contains("M60") || up.starts_with("STANDARD_NV") {
        "NVIDIA GPU (NV-series)"
    } else {
        "NVIDIA GPU (N-series)"
    };
    Some(family)
}

fn extract_vm_sku_from_live_props(live_props: &Value) -> String {
    let inner = live_props
        .get("properties")
        .filter(|v| v.is_object())
        .unwrap_or(live_props);
    for doc in [inner, live_props] {
        for ptr in [
            "/properties/hardwareProfile/vmSize",
            "/hardwareProfile/vmSize",
            "/sku/name",
            "/properties/sku/name",
            "/vm_size",
            "/vmSize",
        ] {
            if let Some(s) = doc
                .pointer(ptr)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return s.to_string();
            }
        }
    }
    String::new()
}

fn is_vmss_resource_type(rt_low: &str) -> bool {
    rt_low.contains("virtualmachinescaleset")
        || rt_low == "vm-scale-set"
        || rt_low.ends_with("/vm-scale-set")
        || rt_low == "vmss"
}

fn detect_vm_os_label(live_props: Option<&Value>) -> &'static str {
    let Some(outer) = live_props else {
        return "unknown";
    };
    let inner = outer
        .get("properties")
        .filter(|v| v.is_object())
        .unwrap_or(outer);
    for doc in [inner, outer] {
        for ptr in [
            "/storageProfile/osDisk/osType",
            "/virtualMachineProfile/storageProfile/osDisk/osType",
        ] {
            if let Some(os_type) = doc.pointer(ptr).and_then(Value::as_str) {
                let low = os_type.trim().to_ascii_lowercase();
                if low.contains("windows") {
                    return "windows";
                }
                if low.contains("linux") {
                    return "linux";
                }
            }
        }
        if doc.pointer("/osProfile/windowsConfiguration").is_some()
            || doc
                .pointer("/virtualMachineProfile/osProfile/windowsConfiguration")
                .is_some()
        {
            return "windows";
        }
        if doc.pointer("/osProfile/linuxConfiguration").is_some()
            || doc
                .pointer("/virtualMachineProfile/osProfile/linuxConfiguration")
                .is_some()
        {
            return "linux";
        }
    }
    "unknown"
}

/// Detects all Azure NVIDIA GPU workloads on a VM, VMSS, or AKS cluster (including multi-pool AKS).
#[must_use]
pub fn detect_azure_nvidia_gpu_workloads_all(
    res: &ObservedOntologyResource,
    live_props: Option<&Value>,
) -> Vec<DetectedNvidiaGpuVm> {
    let Some(props) = live_props else {
        return Vec::new();
    };
    if is_compute_vm_resource_type(&res.resource_type_low)
        || is_vmss_resource_type(&res.resource_type_low)
    {
        let vm_size = extract_vm_sku_from_live_props(props);
        if let Some(family) = infer_azure_nvidia_gpu_family(&vm_size) {
            return vec![DetectedNvidiaGpuVm {
                gpu_family: family,
                vm_size,
                os_label: detect_vm_os_label(Some(props)),
                is_aks_gpu_pool: false,
                pool_name: None,
            }];
        }
        return Vec::new();
    }

    let is_aks = res.resource_type_low.contains("managedclusters")
        || res.resource_type_low.contains("kubernetes");
    if is_aks {
        let mut out = Vec::new();
        let inner = props
            .get("properties")
            .filter(|v| v.is_object())
            .unwrap_or(props);
        for doc in [inner, props] {
            let Some(pools) = doc
                .pointer("/agentPoolProfiles")
                .or_else(|| doc.pointer("/properties/agentPoolProfiles"))
                .and_then(Value::as_array)
            else {
                continue;
            };
            for pool in pools {
                let vm_size = pool
                    .get("vmSize")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                if let Some(family) = infer_azure_nvidia_gpu_family(vm_size) {
                    let os_raw = pool
                        .get("osType")
                        .and_then(Value::as_str)
                        .unwrap_or("Linux")
                        .to_ascii_lowercase();
                    let os_label = if os_raw.contains("windows") {
                        "windows"
                    } else {
                        "linux"
                    };
                    let pool_name = pool
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                    out.push(DetectedNvidiaGpuVm {
                        gpu_family: family,
                        vm_size: vm_size.to_string(),
                        os_label,
                        is_aks_gpu_pool: true,
                        pool_name,
                    });
                }
            }
            if !out.is_empty() {
                return out;
            }
        }
    }

    Vec::new()
}

/// Detects whether an ontology VM, VMSS, or AKS cluster resource hosts an Azure NVIDIA GPU workload.
#[must_use]
pub fn detect_azure_nvidia_gpu_workload(
    res: &ObservedOntologyResource,
    live_props: Option<&Value>,
) -> Option<DetectedNvidiaGpuVm> {
    detect_azure_nvidia_gpu_workloads_all(res, live_props)
        .into_iter()
        .next()
}

/// Applies ontology-grounded Azure NVIDIA GPU VM / VMSS / AKS GPU node-pool scope filtering to
/// `observation_evidence` for NVIDIA GPU driver advisories.
pub(super) fn apply_nvidia_gpu_workload_vm_scope(
    obs_ev: &mut Value,
    onto_index: &GovernanceOntologyIndex,
    advisory_os: NvidiaAdvisoryOs,
    max_obs_items: usize,
) {
    let mut matched: Vec<Value> = Vec::new();
    let mut total_matched = 0usize;
    let mut non_nvidia_vm_count = 0usize;
    let mut os_mismatch_nvidia_count = 0usize;
    let mut seen_ids: HashSet<String> = HashSet::new();

    for (i, res) in onto_index.resources.iter().enumerate() {
        let is_vm = is_compute_vm_resource_type(&res.resource_type_low)
            || is_vmss_resource_type(&res.resource_type_low);
        let is_aks = res.resource_type_low.contains("managedclusters")
            || res.resource_type_low.contains("kubernetes");
        if !is_vm && !is_aks {
            continue;
        }
        if !seen_ids.insert(res.id.clone()) {
            continue;
        }

        let live_props = onto_index.live_props.get(&i);
        let workloads = detect_azure_nvidia_gpu_workloads_all(res, live_props);
        if workloads.is_empty() {
            if is_vm {
                non_nvidia_vm_count += 1;
            }
            continue;
        }

        let mut os_compatible = Vec::new();
        for detected in workloads {
            let os_excluded = match (advisory_os, detected.os_label) {
                (NvidiaAdvisoryOs::LinuxOnly, "windows") => true,
                (NvidiaAdvisoryOs::WindowsOnly, "linux") => true,
                _ => false,
            };
            if os_excluded {
                os_mismatch_nvidia_count += 1;
            } else {
                os_compatible.push(detected);
            }
        }
        let Some(detected) = os_compatible.into_iter().next() else {
            continue;
        };

        total_matched += 1;
        if matched.len() < max_obs_items {
            let os_display = match detected.os_label {
                "linux" => "Linux",
                "windows" => "Windows",
                _ => "OS 미측정",
            };
            let reason_ko = if detected.is_aks_gpu_pool {
                let pool_txt = detected.pool_name.as_deref().unwrap_or("gpu-pool");
                format!(
                    "AKS NVIDIA GPU 노드 풀 실측 매칭 ({} · {} · 풀 {} · {}) — 노드 GPU 드라이버 패치 버전 확인 필요",
                    detected.gpu_family, detected.vm_size, pool_txt, os_display
                )
            } else {
                format!(
                    "Azure NVIDIA GPU VM 실측 매칭 ({} · {} · {}) — 게스트 NVIDIA GPU 드라이버 버전 패치 확인 필요",
                    detected.gpu_family, detected.vm_size, os_display
                )
            };
            matched.push(json!({
                "resource_id": res.id,
                "name": res.name,
                "resource_type": res.resource_type,
                "resource_group": res.resource_group,
                "subscription_id": res.subscription_id,
                "gpu_family": detected.gpu_family,
                "vm_size": detected.vm_size,
                "os_type": detected.os_label,
                "verdict": "candidate",
                "reason_ko": reason_ko,
                "ontology_link": format!("/governance/ontology?item={}", encode_query_component(&res.id))
            }));
        }
    }

    let scope_reason_ko: Option<String> = if total_matched > 0 {
        if non_nvidia_vm_count > 0 || os_mismatch_nvidia_count > 0 {
            Some(format!(
                "구독 인벤토리 실측으로 일반/비대상 VM {}대{}를 제외하고 NVIDIA GPU 워크로드 후보 {}건을 선별했습니다.",
                non_nvidia_vm_count,
                if os_mismatch_nvidia_count > 0 {
                    format!(" 및 OS 불일치 GPU VM {os_mismatch_nvidia_count}대")
                } else {
                    String::new()
                },
                total_matched
            ))
        } else {
            Some(format!(
                "구독 내 NVIDIA GPU 워크로드 {total_matched}건이 식별되어 게스트 GPU 드라이버 버전 확인 대상입니다."
            ))
        }
    } else if os_mismatch_nvidia_count > 0 {
        let target_os = match advisory_os {
            NvidiaAdvisoryOs::LinuxOnly => "Linux",
            NvidiaAdvisoryOs::WindowsOnly => "Windows",
            NvidiaAdvisoryOs::Any => "해당 OS",
        };
        Some(format!(
            "구독 내 NVIDIA GPU VM {os_mismatch_nvidia_count}대가 모두 {target_os} 대상과 다른 OS로 확인되어 해당 없음으로 분류했습니다."
        ))
    } else if onto_index.db_measured && !onto_index.resources.is_empty() {
        Some(if non_nvidia_vm_count > 0 {
            format!(
                "구독 내 가상 머신 {non_nvidia_vm_count}대 중 NVIDIA GPU VM(Standard_NC/ND/NV)이 없어 NVIDIA GPU 드라이버 취약점에 해당하지 않습니다."
            )
        } else {
            String::from(
                "현재 구독의 실측 리소스 인벤토리에 NVIDIA GPU VM 또는 GPU 노드 풀이 없어 해당 없음으로 분류했습니다.",
            )
        })
    } else {
        None
    };

    if let Some(obj) = obs_ev.as_object_mut() {
        let new_tier = if total_matched > 0 {
            "partially_observed"
        } else if onto_index.db_measured && !onto_index.resources.is_empty() {
            "not_in_scope"
        } else {
            "unobservable_manual"
        };
        obj.insert(
            "observability_tier".to_string(),
            Value::String(new_tier.to_string()),
        );
        obj.insert("matched_resources".to_string(), Value::Array(matched.clone()));
        obj.insert(
            "truncated".to_string(),
            Value::Bool(total_matched > max_obs_items),
        );
        if non_nvidia_vm_count > 0 {
            obj.insert(
                "excluded_non_nvidia_vm_count".to_string(),
                json!(non_nvidia_vm_count),
            );
        }
        if let Some(reason) = scope_reason_ko {
            obj.insert("scope_reason_ko".to_string(), Value::String(reason));
        }
        if let Some(sum) = obj.get_mut("summary").and_then(Value::as_object_mut) {
            sum.insert("matched_total".to_string(), json!(total_matched));
            sum.insert(
                "unverified_candidate_count".to_string(),
                json!(matched.len()),
            );
        }
    }
}

/// Builds a concise NVIDIA GPU driver CVE posture summary for `/api/v1/operations/gpu`,
/// cross-referencing synchronized NVIDIA GPU driver CVEs with discovered GPU nodes/VMs.
#[must_use]
pub fn build_nvidia_driver_cve_summary(
    effective: &EffectiveCveCatalog,
    gpu_nodes: &[Value],
) -> Value {
    let mut nvidia_cves: Vec<&super::MsrcCveEntry> = Vec::new();
    let mut critical_count = 0usize;
    let mut high_count = 0usize;
    let mut kev_count = 0usize;

    for cve in &effective.catalog.cves {
        let feed = effective
            .entry_source_feeds
            .get(&cve.cve_id)
            .map(String::as_str);
        if !is_nvidia_gpu_driver_advisory(&cve.primary_product_name, &cve.title, feed) {
            continue;
        }
        if cve.severity == "critical" {
            critical_count += 1;
        } else if cve.severity == "high" {
            high_count += 1;
        }
        if cve.exploit_status == "exploited" || effective.entry_cisa_kev.contains(&cve.cve_id) {
            kev_count += 1;
        }
        nvidia_cves.push(cve);
    }

    let mut nvidia_node_count = 0usize;
    let mut driver_measured_count = 0usize;
    let mut epistemic_verified_vulnerable = 0usize;
    let mut epistemic_verified_patched = 0usize;
    let mut epistemic_unmeasured = 0usize;
    let mut epistemic_stale = 0usize;
    let mut epistemic_conflicting = 0usize;
    let mut node_assessments: Vec<Value> = Vec::new();

    for node in gpu_nodes {
        let model = node.get("model").and_then(Value::as_str).unwrap_or("");
        let vm_size = node.get("vm_size").and_then(Value::as_str).unwrap_or("");
        let vendor = node.get("gpu_vendor").and_then(Value::as_str).unwrap_or("");
        let is_nvidia = vendor.eq_ignore_ascii_case("nvidia")
            || model.to_ascii_lowercase().contains("nvidia")
            || infer_azure_nvidia_gpu_family(vm_size).is_some();
        if !is_nvidia {
            continue;
        }
        nvidia_node_count += 1;

        let gpu_id = node
            .get("gpu_id")
            .and_then(Value::as_str)
            .unwrap_or("gpu-node");
        let provenance = node.get("driver_provenance");
        let prov_epistemic = provenance
            .and_then(|p| p.get("epistemic_state"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let ext_signal_only = provenance
            .and_then(|p| p.get("extension_signal_only"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let is_conflicting = prov_epistemic == "conflicting_evidence";
        let is_stale_prov = prov_epistemic == "stale_evidence"
            || node.get("stale").and_then(Value::as_bool) == Some(true);

        let driver_ver = if is_conflicting || is_stale_prov || ext_signal_only {
            None
        } else {
            node.get("driver_version")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };

        let mut matched_vulnerable: Vec<String> = Vec::new();
        let mut matched_patched_count = 0usize;
        if let Some(dv) = driver_ver {
            driver_measured_count += 1;
            for cve in &nvidia_cves {
                match nvidia_driver_version_affected(dv, &cve.remediation_summary) {
                    Some(true) => {
                        if matched_vulnerable.len() < 10 {
                            matched_vulnerable.push(cve.cve_id.clone());
                        }
                    }
                    Some(false) => matched_patched_count += 1,
                    None => {}
                }
            }
        }

        let (assessment_status, epistemic_state) = if is_conflicting {
            epistemic_conflicting += 1;
            ("conflicting_evidence", "conflicting_evidence")
        } else if is_stale_prov {
            epistemic_stale += 1;
            ("stale_driver_evidence", "stale_evidence")
        } else if nvidia_cves.is_empty() {
            epistemic_unmeasured += 1;
            ("feed_not_synced", "unmeasured")
        } else if ext_signal_only {
            epistemic_unmeasured += 1;
            ("extension_signal_only_unmeasured", "unmeasured")
        } else if driver_ver.is_none() {
            epistemic_unmeasured += 1;
            ("driver_version_unmeasured", "unmeasured")
        } else if !matched_vulnerable.is_empty() {
            epistemic_verified_vulnerable += 1;
            ("vulnerable_driver_branch", "verified_vulnerable")
        } else if matched_patched_count > 0 {
            epistemic_verified_patched += 1;
            ("patched_driver_branch", "verified_patched")
        } else {
            epistemic_unmeasured += 1;
            ("manual_branch_review", "unmeasured")
        };

        node_assessments.push(json!({
            "gpu_id": gpu_id,
            "model": model,
            "vm_size": vm_size,
            "driver_version": driver_ver,
            "assessment_status": assessment_status,
            "epistemic_state": epistemic_state,
            "driver_provenance": provenance.cloned().unwrap_or(Value::Null),
            "vulnerable_cves": matched_vulnerable,
            "patched_checked_count": matched_patched_count,
            "governance_link": "/governance/rules?view=security&search=NVIDIA"
        }));
    }

    let top_cves: Vec<Value> = nvidia_cves
        .iter()
        .take(5)
        .map(|c| {
            json!({
                "cve_id": c.cve_id,
                "title": c.title,
                "severity": c.severity,
                "cvss_base_score": c.cvss_base_score,
                "exploit_status": c.exploit_status,
                "primary_product_name": c.primary_product_name,
                "remediation_summary": c.remediation_summary,
                "release_date": c.release_date,
                "source_url": c.source_url,
            })
        })
        .collect();

    json!({
        "feed_status": effective.live_meta.status,
        "synced_at_unix": effective.live_meta.synced_at_unix,
        "total_cves": nvidia_cves.len(),
        "critical_count": critical_count,
        "high_count": high_count,
        "kev_count": kev_count,
        "nvidia_gpu_node_count": nvidia_node_count,
        "driver_measured_node_count": driver_measured_count,
        "epistemic_counts": {
            "verified_vulnerable": epistemic_verified_vulnerable,
            "verified_patched": epistemic_verified_patched,
            "unmeasured": epistemic_unmeasured,
            "stale_evidence": epistemic_stale,
            "conflicting_evidence": epistemic_conflicting
        },
        "safety_posture": {
            "zero_touch_default": true,
            "auto_patch_disabled": true,
            "auto_reboot_disabled": true,
            "tier4_opt_in_default_off": true
        },
        "governance_cve_url": "/governance/rules?view=security&search=NVIDIA",
        "top_cves": top_cves,
        "node_assessments": node_assessments
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn parses_nvd_nvidia_gpu_page_extracting_cvss_platforms_fixed_versions_and_nvidia_url() {
        let sample = r#"{
            "resultsPerPage": 2,
            "startIndex": 0,
            "totalResults": 2,
            "vulnerabilities": [
                {
                    "cve": {
                        "id": "CVE-2025-23244",
                        "published": "2025-04-29T18:15:00.000",
                        "vulnStatus": "Analyzed",
                        "descriptions": [
                            { "lang": "en", "value": "NVIDIA GPU Display Driver for Linux and Windows contains a vulnerability in the kernel mode layer where an out-of-bounds write may lead to privilege escalation." }
                        ],
                        "metrics": {
                            "cvssMetricV31": [{
                                "type": "Primary",
                                "cvssData": {
                                    "baseScore": 8.8,
                                    "baseSeverity": "HIGH",
                                    "vectorString": "CVSS:3.1/AV:L/AC:L/PR:L/UI:N/S:C/C:H/I:H/A:H"
                                }
                            }]
                        },
                        "weaknesses": [{
                            "description": [{ "lang": "en", "value": "CWE-787" }]
                        }],
                        "configurations": [{
                            "nodes": [
                                {
                                    "cpeMatch": [
                                        {
                                            "vulnerable": true,
                                            "criteria": "cpe:2.3:a:nvidia:gpu_display_driver:*:*:*:*:*:*:*:*",
                                            "versionEndExcluding": "550.163.01"
                                        },
                                        {
                                            "vulnerable": true,
                                            "criteria": "cpe:2.3:a:nvidia:gpu_display_driver:*:*:*:*:*:*:*:*",
                                            "versionEndExcluding": "570.133.20"
                                        }
                                    ]
                                },
                                {
                                    "cpeMatch": [
                                        { "vulnerable": false, "criteria": "cpe:2.3:o:linux:linux_kernel:-:*:*:*:*:*:*:*" },
                                        { "vulnerable": false, "criteria": "cpe:2.3:o:microsoft:windows:-:*:*:*:*:*:*:*" }
                                    ]
                                }
                            ]
                        }],
                        "references": [
                            { "url": "https://nvidia.custhelp.com/app/answers/detail/a_id/5630" }
                        ]
                    }
                },
                {
                    "cve": {
                        "id": "CVE-2025-99999",
                        "vulnStatus": "Rejected",
                        "descriptions": [{ "lang": "en", "value": "Rejected duplicate." }]
                    }
                }
            ]
        }"#;

        let page = parse_nvd_nvidia_gpu_page(sample).expect("parse nvd nvidia page");
        assert_eq!(page.total_results, 2);
        assert_eq!(page.entries.len(), 1, "Rejected CVEs must be excluded");
        let e = &page.entries[0];
        assert_eq!(e.cve_id, "CVE-2025-23244");
        assert_eq!(e.tracking_id, "NVIDIA-PSIRT-5630");
        assert_eq!(e.severity, "high");
        assert!((e.cvss_base_score - 8.8).abs() < 0.01);
        assert_eq!(e.source_feed, NVIDIA_GPU_SOURCE_FEED);
        assert_eq!(e.primary_product_name, "NVIDIA GPU Display Driver (Linux / Windows)");
        assert_eq!(
            e.source_url,
            "https://nvidia.custhelp.com/app/answers/detail/a_id/5630"
        );
        assert!(e.remediation_summary.contains(">= 550.163.01"));
        assert!(e.remediation_summary.contains(">= 570.133.20"));
        assert_eq!(e.cwes, vec!["CWE-787"]);
    }

    #[test]
    fn nvidia_driver_version_comparison_respects_major_branch_boundaries() {
        let rem = "Upgrade NVIDIA GPU Display Driver (Linux) to a patched driver release (>= 550.163.01, >= 570.133.20) per the official NVIDIA Security Bulletin.";
        assert_eq!(nvidia_driver_version_affected("550.127.05", rem), Some(true));
        assert_eq!(nvidia_driver_version_affected("550.163.01", rem), Some(false));
        assert_eq!(nvidia_driver_version_affected("570.144", rem), Some(false));
        assert_eq!(nvidia_driver_version_affected("535.183.01", rem), None);
        assert_eq!(nvidia_driver_version_affected("invalid", rem), None);
    }

    #[test]
    fn azure_nvidia_gpu_sku_classifier_distinguishes_nvidia_amd_and_cpu_vms() {
        assert_eq!(
            infer_azure_nvidia_gpu_family("Standard_NC24ads_A100_v4"),
            Some("NVIDIA A100")
        );
        assert_eq!(
            infer_azure_nvidia_gpu_family("Standard_ND96isr_H100_v5"),
            Some("NVIDIA H100")
        );
        assert_eq!(
            infer_azure_nvidia_gpu_family("Standard_NV36ads_A10_v5"),
            Some("NVIDIA A10")
        );
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_ND96isr_MI300X_v5"), None);
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_NV32as_V710_v5"), None);
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_D4s_v5"), None);
    }

    fn make_vm(id: &str, name: &str) -> ObservedOntologyResource {
        ObservedOntologyResource {
            id: id.to_string(),
            name: name.to_string(),
            resource_type: "Microsoft.Compute/virtualMachines".to_string(),
            resource_type_low: "microsoft.compute/virtualmachines".to_string(),
            resource_group: "rg-gpu".to_string(),
            subscription_id: "sub-1".to_string(),
        }
    }

    #[test]
    fn nvidia_gpu_vm_scope_matches_nvidia_vms_and_marks_cpu_only_subscriptions_not_in_scope() {
        // 1. Subscription with 1 CPU VM + 1 NVIDIA A100 Linux VM -> matches only NVIDIA VM.
        let mut live_props = HashMap::new();
        live_props.insert(
            0,
            json!({
                "properties": {
                    "hardwareProfile": { "vmSize": "Standard_D4s_v5" },
                    "storageProfile": { "osDisk": { "osType": "Linux" } }
                }
            }),
        );
        live_props.insert(
            1,
            json!({
                "properties": {
                    "hardwareProfile": { "vmSize": "Standard_NC24ads_A100_v4" },
                    "storageProfile": { "osDisk": { "osType": "Linux" } }
                }
            }),
        );
        let onto_mixed = GovernanceOntologyIndex {
            resources: vec![make_vm("vm-cpu-1", "vm-cpu-1"), make_vm("vm-gpu-a100", "vm-gpu-a100")],
            by_id: HashMap::new(),
            canon_masks: vec![],
            live_props,
            latest_updated_secs: 0,
            db_measured: true,
        };
        let mut obs_ev = json!({
            "observability_tier": "unobservable_manual",
            "matched_resources": [],
            "summary": { "matched_total": 0, "unverified_candidate_count": 0 }
        });
        apply_nvidia_gpu_workload_vm_scope(&mut obs_ev, &onto_mixed, NvidiaAdvisoryOs::LinuxOnly, 12);
        assert_eq!(obs_ev["observability_tier"], "partially_observed");
        assert_eq!(obs_ev["summary"]["matched_total"], 1);
        assert_eq!(obs_ev["matched_resources"][0]["name"], "vm-gpu-a100");
        assert_eq!(obs_ev["matched_resources"][0]["gpu_family"], "NVIDIA A100");
        assert_eq!(obs_ev["excluded_non_nvidia_vm_count"], 1);

        // 2. Windows-only NVIDIA CVE on Linux-only NVIDIA GPU VM -> not_in_scope.
        let mut obs_ev_win = json!({
            "observability_tier": "unobservable_manual",
            "matched_resources": [],
            "summary": { "matched_total": 0, "unverified_candidate_count": 0 }
        });
        apply_nvidia_gpu_workload_vm_scope(
            &mut obs_ev_win,
            &onto_mixed,
            NvidiaAdvisoryOs::WindowsOnly,
            12,
        );
        assert_eq!(obs_ev_win["observability_tier"], "not_in_scope");
        assert_eq!(obs_ev_win["summary"]["matched_total"], 0);

        // 3. Subscription with only CPU VMs -> not_in_scope.
        let mut cpu_only_props = HashMap::new();
        cpu_only_props.insert(
            0,
            json!({
                "properties": {
                    "hardwareProfile": { "vmSize": "Standard_D8s_v5" },
                    "storageProfile": { "osDisk": { "osType": "Linux" } }
                }
            }),
        );
        let onto_cpu = GovernanceOntologyIndex {
            resources: vec![make_vm("vm-cpu-only", "vm-cpu-only")],
            by_id: HashMap::new(),
            canon_masks: vec![],
            live_props: cpu_only_props,
            latest_updated_secs: 0,
            db_measured: true,
        };
        let mut obs_ev_cpu = json!({
            "observability_tier": "unobservable_manual",
            "matched_resources": [],
            "summary": { "matched_total": 0, "unverified_candidate_count": 0 }
        });
        apply_nvidia_gpu_workload_vm_scope(&mut obs_ev_cpu, &onto_cpu, NvidiaAdvisoryOs::Any, 12);
        assert_eq!(obs_ev_cpu["observability_tier"], "not_in_scope");
        assert!(obs_ev_cpu["scope_reason_ko"]
            .as_str()
            .unwrap_or("")
            .contains("NVIDIA GPU VM"));
    }

    #[test]
    fn build_nvidia_driver_cve_summary_cross_references_gpu_vms_and_driver_branches() {
        let mut feeds = HashMap::new();
        feeds.insert(
            String::from("CVE-2025-23244"),
            String::from(NVIDIA_GPU_SOURCE_FEED),
        );
        let effective = EffectiveCveCatalog {
            catalog: super::super::MsrcCsafCatalogCache {
                source_revision: String::from("test+live"),
                advisories_digest: String::new(),
                crosswalk_digest: String::new(),
                total_advisories: 1,
                product_mapping_count: 1,
                exploited_count: 0,
                publicly_disclosed_count: 1,
                critical_count: 0,
                high_count: 1,
                medium_count: 0,
                low_count: 0,
                loaded_at_unix: 1_796_715_000,
                cves: vec![super::super::MsrcCveEntry {
                    cve_id: String::from("CVE-2025-23244"),
                    tracking_id: String::from("NVIDIA-PSIRT-5630"),
                    title: String::from("NVIDIA GPU Display Driver for Linux out-of-bounds write"),
                    severity: String::from("high"),
                    cvss_base_score: 8.8,
                    cvss_temporal_score: 0.0,
                    cvss_vector: String::new(),
                    exploit_status: String::from("unproven"),
                    publicly_disclosed: true,
                    priority_tier: String::from("P1"),
                    kev_sla_tier: String::from("P1"),
                    kev_sla_ko: String::from("72시간 긴급"),
                    release_date: String::from("2025-04-29T18:15:00Z"),
                    source_url: String::from("https://nvidia.custhelp.com/app/answers/detail/a_id/5630"),
                    signature_verified: true,
                    affected_product_ids: Vec::new(),
                    primary_product_name: String::from("NVIDIA GPU Display Driver (Linux)"),
                    canonical_resource_types: vec![String::from("compute.vm")],
                    remediation_summary: String::from(
                        "Upgrade NVIDIA GPU Display Driver (Linux) to a patched driver release (>= 550.163.01) per the official NVIDIA Security Bulletin.",
                    ),
                    kb_articles: Vec::new(),
                    recommended_actions: vec![String::from("upgrade_nvidia_gpu_driver")],
                    search_blob: String::from("cve-2025-23244 nvidia gpu display driver"),
                }],
            },
            live_meta: super::super::LiveCveFeedMeta {
                status: String::from("synced"),
                synced_at_unix: 1_796_715_000,
                nvidia_gpu_count: 1,
                ..Default::default()
            },
            entry_source_feeds: feeds,
            entry_kev_due_dates: HashMap::new(),
            entry_cisa_kev: HashSet::new(),
        };

        let gpu_nodes = vec![
            json!({
                "gpu_id": "vm-gpu-vuln",
                "model": "NVIDIA A100 (Standard_NC24ads_A100_v4)",
                "vm_size": "Standard_NC24ads_A100_v4",
                "gpu_vendor": "NVIDIA",
                "driver_version": "550.127.05"
            }),
            json!({
                "gpu_id": "vm-gpu-patched",
                "model": "NVIDIA H100 (Standard_ND96isr_H100_v5)",
                "vm_size": "Standard_ND96isr_H100_v5",
                "gpu_vendor": "NVIDIA",
                "driver_version": "550.163.01"
            }),
            json!({
                "gpu_id": "vm-gpu-inventory-only",
                "model": "NVIDIA A10 (Standard_NV6ads_A10_v5)",
                "vm_size": "Standard_NV6ads_A10_v5",
                "gpu_vendor": "NVIDIA",
                "driver_version": null
            }),
            json!({
                "gpu_id": "vm-amd-mi300x",
                "model": "AMD Instinct MI300X (Standard_ND96isr_MI300X_v5)",
                "vm_size": "Standard_ND96isr_MI300X_v5",
                "gpu_vendor": "AMD",
                "driver_version": null
            }),
        ];

        let summary = build_nvidia_driver_cve_summary(&effective, &gpu_nodes);
        assert_eq!(summary["total_cves"], 1);
        assert_eq!(summary["nvidia_gpu_node_count"], 3);
        assert_eq!(summary["driver_measured_node_count"], 2);
        let assessments = summary["node_assessments"].as_array().expect("assessments");
        assert_eq!(assessments.len(), 3);
        assert_eq!(assessments[0]["assessment_status"], "vulnerable_driver_branch");
        assert_eq!(assessments[0]["epistemic_state"], "verified_vulnerable");
        assert_eq!(assessments[0]["vulnerable_cves"][0], "CVE-2025-23244");
        assert_eq!(assessments[1]["assessment_status"], "patched_driver_branch");
        assert_eq!(assessments[1]["epistemic_state"], "verified_patched");
        assert_eq!(assessments[2]["assessment_status"], "driver_version_unmeasured");
        assert_eq!(assessments[2]["epistemic_state"], "unmeasured");
        assert_eq!(summary["safety_posture"]["zero_touch_default"], true);
        assert_eq!(summary["safety_posture"]["auto_patch_disabled"], true);
        assert_eq!(summary["safety_posture"]["auto_reboot_disabled"], true);
        assert_eq!(summary["safety_posture"]["tier4_opt_in_default_off"], true);

        // Verify fail-closed epistemic handling for conflicting, stale, and Tier 3 extension-only nodes
        let edge_nodes = vec![
            json!({
                "gpu_id": "vm-conflict",
                "model": "NVIDIA H100",
                "gpu_vendor": "NVIDIA",
                "driver_version": "550.163.01",
                "driver_provenance": { "epistemic_state": "conflicting_evidence", "extension_signal_only": false }
            }),
            json!({
                "gpu_id": "vm-stale",
                "model": "NVIDIA H100",
                "gpu_vendor": "NVIDIA",
                "driver_version": "550.163.01",
                "stale": true,
                "driver_provenance": { "epistemic_state": "stale_evidence", "extension_signal_only": false }
            }),
            json!({
                "gpu_id": "vm-ext-only",
                "model": "NVIDIA H100",
                "gpu_vendor": "NVIDIA",
                "driver_version": null,
                "driver_provenance": { "epistemic_state": "unmeasured", "extension_signal_only": true, "extension_version": "1.12" }
            }),
        ];
        let edge_summary = build_nvidia_driver_cve_summary(&effective, &edge_nodes);
        let edge_assess = edge_summary["node_assessments"].as_array().expect("edge assessments");
        assert_eq!(edge_assess[0]["assessment_status"], "conflicting_evidence");
        assert_eq!(edge_assess[0]["epistemic_state"], "conflicting_evidence");
        assert!(edge_assess[0]["driver_version"].is_null());
        assert_eq!(edge_assess[1]["assessment_status"], "stale_driver_evidence");
        assert_eq!(edge_assess[1]["epistemic_state"], "stale_evidence");
        assert_eq!(edge_assess[2]["assessment_status"], "extension_signal_only_unmeasured");
        assert_eq!(edge_assess[2]["epistemic_state"], "unmeasured");
        assert_eq!(edge_summary["epistemic_counts"]["conflicting_evidence"], 1);
        assert_eq!(edge_summary["epistemic_counts"]["stale_evidence"], 1);
        assert_eq!(edge_summary["epistemic_counts"]["unmeasured"], 1);
    }

    #[test]
    fn nvidia_gpu_scope_excludes_amd_nvv4_and_detects_vmss_and_multipool_aks() {
        // AMD MI25 NVv4 and MI325X must NEVER trigger NVIDIA false positives:
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_NV4as_v4"), None);
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_NV32as_v4"), None);
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_ND96isr_MI325X_v5"), None);
        // Blackwell SKUs detected cleanly:
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_ND96isr_GB200_v6"), Some("NVIDIA GB200"));
        assert_eq!(infer_azure_nvidia_gpu_family("Standard_NCads_B200_v5"), Some("NVIDIA B200"));

        let vmss = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.Compute/virtualMachineScaleSets/vmss-gpu-01".to_string(),
            name: "vmss-gpu-01".to_string(),
            resource_type: "Microsoft.Compute/virtualMachineScaleSets".to_string(),
            resource_type_low: "microsoft.compute/virtualmachinescalesets".to_string(),
            resource_group: "rg-ai".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let aks_multi = ObservedOntologyResource {
            id: "/subscriptions/sub-1/resourceGroups/rg-ai/providers/Microsoft.ContainerService/managedClusters/aks-multi-gpu".to_string(),
            name: "aks-multi-gpu".to_string(),
            resource_type: "Microsoft.ContainerService/managedClusters".to_string(),
            resource_type_low: "microsoft.containerservice/managedclusters".to_string(),
            resource_group: "rg-ai".to_string(),
            subscription_id: "sub-1".to_string(),
        };
        let mut live_props = HashMap::new();
        live_props.insert(
            0,
            json!({
                "sku": { "name": "Standard_NC24ads_A100_v4" },
                "properties": {
                    "virtualMachineProfile": {
                        "storageProfile": { "osDisk": { "osType": "Linux" } }
                    }
                }
            }),
        );
        live_props.insert(
            1,
            json!({
                "properties": {
                    "agentPoolProfiles": [
                        { "name": "gpulinux", "vmSize": "Standard_NC4as_T4_v3", "osType": "Linux" },
                        { "name": "gpuwin", "vmSize": "Standard_NV6ads_A10_v5", "osType": "Windows" }
                    ]
                }
            }),
        );
        let onto = GovernanceOntologyIndex {
            resources: vec![vmss, aks_multi],
            by_id: HashMap::new(),
            canon_masks: vec![],
            live_props,
            latest_updated_secs: 1_796_000_000,
            db_measured: true,
        };

        let mut obs_linux = json!({ "summary": {} });
        apply_nvidia_gpu_workload_vm_scope(&mut obs_linux, &onto, NvidiaAdvisoryOs::LinuxOnly, 10);
        assert_eq!(obs_linux["summary"]["matched_total"], 2, "must match both GPU VMSS and Linux AKS GPU pool");

        let mut obs_win = json!({ "summary": {} });
        apply_nvidia_gpu_workload_vm_scope(&mut obs_win, &onto, NvidiaAdvisoryOs::WindowsOnly, 10);
        assert_eq!(obs_win["summary"]["matched_total"], 1, "must match second Windows GPU pool on multi-pool AKS");
        assert_eq!(obs_win["matched_resources"][0]["name"], "aks-multi-gpu");
    }
}
