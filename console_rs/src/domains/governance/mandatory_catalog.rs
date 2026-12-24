//! Mandatory monitoring definitions (`/api/v1/governance/mandatory-controls`).
//!
//! The catalog is compiled in like the sibling `subscription-security/rules.json`, so a dev
//! checkout and the packaged image serve the same definitions. These are not detection rules and
//! never enter the rule totals, paging, or the severity lock.

use super::*;
use serde::{Deserialize, Serialize};

const CATALOG_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/mandatory-controls.json");
const DETECTORS_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/extended-148-detectors.json");
const SHIELD_RULES_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/rules.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Tier {
    Core,
    Extended,
}

/// A related detection with its name and the detection rule that carries it.
#[derive(Clone, Debug, Serialize)]
pub(super) struct DetectionRef {
    pub id: String,
    pub rule_id: String,
    pub title_en: String,
    pub title_ko: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct MandatoryDefinition {
    pub id: String,
    /// Monitored area: `activity_log`, `periodic_query` or `extended`. Not the same as the tier.
    pub section: String,
    pub tier: Tier,
    pub title_en: String,
    pub title_ko: String,
    pub priority: String,
    pub azure_operations: Vec<String>,
    pub data_sources: Vec<String>,
    /// Filled from [`criteria_en`] when the catalog has no English text.
    #[serde(default)]
    pub criteria_en: String,
    pub criteria_ko: String,
    pub rollout_mode: String,
    #[serde(default)]
    pub mitre_techniques: Vec<String>,
    #[serde(default)]
    pub existing_det_refs: Vec<String>,
    /// `existing_det_refs` with names, filled from the detector and rule catalogs.
    #[serde(skip_deserializing)]
    pub detections: Vec<DetectionRef>,
}

#[derive(Debug, Deserialize)]
struct CatalogFile {
    catalog_id: String,
    controls: Vec<MandatoryDefinition>,
}

/// English wording of the catalog's `criteria_ko`, by control.
fn criteria_en(id: &str) -> &'static str {
    match id.strip_prefix("fdai.mon.").unwrap_or(id) {
        "al-01" | "al-23" | "al-26" | "al-28" => "Any caller outside the deployment pipelines",
        "al-02" | "al-21" => "Any caller outside the allowlist",
        "al-03" => "Callers outside the allowlist, or repeated calls",
        "al-04" => "Callers outside the allowlist, a new IP address, or repeated calls within 10 minutes",
        "al-05" => "Starting a stopped app, or any start between 00:00 and 06:00",
        "al-06" => "Owner or Contributor granted, or a caller outside the allowlist (allowed in daytime only)",
        "al-07" | "al-11" | "al-12" | "al-13" | "al-15" | "al-16" => "Every occurrence",
        "al-08" => "A subscription or region that is not approved",
        "al-09" => "Every new app or slot, and slots named restore-*",
        "al-10" => "A rule that allows the internet, or a new public IP address",
        "al-14" => "Every occurrence (possible attempt to avoid detection)",
        "al-17" => "A plan is switched to Free",
        "al-18" => "Changed to allow=true",
        "al-19" => "Callers outside the allowlist, a new IP address, or repeated calls",
        "al-20" => "A model or capacity that is not approved",
        "al-22" => "Links issued by a caller outside allowed_disk_export_callers",
        "al-24" => "Every deletion; a change only when it turns soft delete off",
        "al-25" => "Every deletion and purge; an access policy change by a caller outside the deployment pipelines",
        "al-27" => "Every occurrence, without exception",
        "al-29" => "Callers outside the allowlist and the deployment pipelines",
        "al-30" => "Every deletion; a change only when the WAF is set to detection mode or disabled, or threat intelligence is Off",
        "al-31" => "A high-cost VM size (high_cost_vm_size_prefixes) requested by a caller outside approved_high_cost_compute_callers",
        "al-32" => "Every deletion and purge; a change only when retention drops below min_log_retention_days (default 30 days)",
        "pq-01" => "A stopped app receives requests; or between 00:00 and 06:00 KST, traffic, CPU time or connections reach 3 times the two-week average for the same hours. Slots and staging included",
        "pq-02" => "restore-* or unapproved slots, Microsoft.Web/serverFarms delegation, Basic Auth turned on, NSG or SQL firewall open to the internet, new public IP addresses. Higher priority when the caller is not a deployment pipeline",
        "pq-03" => "Deployments from outside the pipelines (zip, Kudu, file write); a weekly list of apps with WEBSITE_RUN_FROM_PACKAGE other than 1 or SCM Basic Auth on; optional check of Kudu files, WebJobs, processes and traces",
        "ex-01" => "Sign-ins from many regions or IP addresses in a short time, success after failures, impossible travel",
        "ex-02" => "A sign-in that succeeded without MFA although Conditional Access should require it",
        "ex-03" => "Callers outside the allowlist, a new IP address, repeated calls within 10 minutes, or right after a role assignment",
        "ex-04" => "Destinations outside the allowlist, or large transfers (firewall logs, VNet flow logs, DNS, NAT)",
        "ex-05" => "Every high-priority event is sent to Teams and SMS through an Action Group",
        "ex-06" => "Usage metric alerts and budget alerts, with an approval-gated containment runbook",
        "ex-07" => "Entra audit log: credential or owner added, or consent granted to an app",
        "ex-08" => "Entra service principal sign-in log: an IP address outside the baseline",
        "ex-09" => "Key Vault diagnostic log: a new caller, or bulk reads",
        "ex-10" => "Metric alerts (dynamic threshold) and diagnostic logs: surge in tokens or requests, surge in 401 or 429, new IP address",
        "ex-11" => "Checks that the App Service, Resource Manager, Storage, Key Vault and AI services plans are on (review the cost first)",
        "ex-12" => "One caller successfully deletes 20 or more different resources (mass_delete_threshold_10m) within 10 minutes",
        "ex-13" => "Entra audit log: an administrator role (privileged_directory_roles) is granted; PIM activations and requests are excluded",
        "ex-14" => "Entra audit log: an administrator registers or changes another user's MFA method, or a Temporary Access Pass is registered",
        "ex-15" => "Entra audit log: domain authentication, federation, cross-tenant access or synchronization is changed successfully",
        _ => "",
    }
}

/// Every detection a control can refer to: detectors by `DET-*`, shield rules by id or signature.
fn detection_index() -> Result<HashMap<String, DetectionRef>, String> {
    #[derive(Deserialize)]
    struct Detector {
        id: String,
        rule_id: String,
        title_en: String,
        title_ko: String,
    }
    #[derive(Deserialize)]
    struct DetectorFile {
        detectors: Vec<Detector>,
    }
    #[derive(Deserialize)]
    struct ShieldRule {
        id: String,
        signature_id: String,
        title_en: String,
        title_ko: String,
    }
    #[derive(Deserialize)]
    struct ShieldFile {
        rules: Vec<ShieldRule>,
    }
    let detectors: DetectorFile = serde_json::from_str(DETECTORS_JSON)
        .map_err(|e| format!("mandatory_detector_parse_error:{e}"))?;
    let shield: ShieldFile = serde_json::from_str(SHIELD_RULES_JSON)
        .map_err(|e| format!("mandatory_shield_rule_parse_error:{e}"))?;
    let mut index = HashMap::new();
    for d in detectors.detectors {
        let entry = DetectionRef {
            id: d.id.clone(),
            rule_id: d.rule_id,
            title_en: d.title_en,
            title_ko: d.title_ko,
        };
        index.insert(d.id, entry);
    }
    for r in shield.rules {
        for key in [r.id.clone(), r.signature_id] {
            let entry = DetectionRef {
                id: key.clone(),
                rule_id: r.id.clone(),
                title_en: r.title_en.clone(),
                title_ko: r.title_ko.clone(),
            };
            index.insert(key, entry);
        }
    }
    Ok(index)
}

fn parse_catalog(raw: &str) -> Result<Vec<MandatoryDefinition>, String> {
    let file: CatalogFile =
        serde_json::from_str(raw).map_err(|e| format!("mandatory_catalog_parse_error:{e}"))?;
    if file.catalog_id != "fdai.subscription-security.mandatory" {
        return Err(String::from("mandatory_catalog_unexpected_id"));
    }
    let mut controls = file.controls;
    let index = detection_index()?;
    for control in &mut controls {
        control.detections = control
            .existing_det_refs
            .iter()
            .filter_map(|id| index.get(id).cloned())
            .collect();
        if control.criteria_en.is_empty() {
            control.criteria_en = criteria_en(&control.id).to_string();
        }
    }
    Ok(controls)
}

pub(super) fn mandatory_definitions() -> Result<&'static [MandatoryDefinition], &'static str> {
    static DEFINITIONS: OnceLock<Result<Vec<MandatoryDefinition>, String>> = OnceLock::new();
    match DEFINITIONS.get_or_init(|| parse_catalog(CATALOG_JSON)) {
        Ok(list) => Ok(list),
        Err(reason) => Err(reason),
    }
}

pub(super) async fn api_governance_mandatory_controls() -> Response {
    match mandatory_definitions() {
        Ok(controls) => {
            let count = |tier| controls.iter().filter(|c| c.tier == tier).count();
            json_no_store_response(json!({
                "total": controls.len(),
                "tiers": { "core": count(Tier::Core), "extended": count(Tier::Extended) },
                "controls": controls,
            }))
        }
        Err(reason) => json_no_store_status(
            StatusCode::INTERNAL_SERVER_ERROR,
            json!({ "error": "mandatory_catalog_unavailable", "reason": reason }),
        ),
    }
}
