// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Mandatory monitoring definitions (`/api/v1/governance/mandatory-controls`).
//!
//! The catalog is compiled in like the sibling `subscription-security/rules.json`, so a dev
//! checkout and the packaged image serve the same definitions. These are not detection rules and
//! never enter the rule totals, paging, or the severity lock.

use super::*;
use serde::{Deserialize, Serialize};

const CATALOG_JSON: &str =
    include_str!("../../../../rule-catalog/subscription-security/mandatory-controls.json");
const WORDS_JSON: &str = include_str!("mandatory_words.json");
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
    /// Subject on the Rules screen: `account`, `secret`, `net`, `ai`, `app` or `guard`.
    #[serde(skip_deserializing)]
    pub group: String,
    pub tier: Tier,
    pub title_en: String,
    pub title_ko: String,
    pub priority: String,
    pub azure_operations: Vec<String>,
    pub data_sources: Vec<String>,
    /// When it alerts. Titles and criteria come from `mandatory_words.json`.
    #[serde(default)]
    pub criteria_en: String,
    pub criteria_ko: String,
    /// Why it matters, in one sentence.
    #[serde(skip_deserializing)]
    pub risk_en: String,
    #[serde(skip_deserializing)]
    pub risk_ko: String,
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

/// What the Rules screen says about a control. The catalog keeps the notes for the engine.
#[derive(Debug, Deserialize)]
struct Words {
    group: String,
    title_en: String,
    title_ko: String,
    criteria_en: String,
    criteria_ko: String,
    risk_en: String,
    risk_ko: String,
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
    let mut words: HashMap<String, Words> = serde_json::from_str(WORDS_JSON)
        .map_err(|e| format!("mandatory_words_parse_error:{e}"))?;
    for control in &mut controls {
        control.detections = control
            .existing_det_refs
            .iter()
            .filter_map(|id| index.get(id).cloned())
            .collect();
        let Some(w) = words.remove(&control.id) else {
            return Err(format!("mandatory_words_missing:{}", control.id));
        };
        control.group = w.group;
        control.title_en = w.title_en;
        control.title_ko = w.title_ko;
        control.criteria_en = w.criteria_en;
        control.criteria_ko = w.criteria_ko;
        control.risk_en = w.risk_en;
        control.risk_ko = w.risk_ko;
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
