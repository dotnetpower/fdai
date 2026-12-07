//! Closed-Vocabulary, Non-Turing-Complete Declarative Threat Pattern AST & Provenance Contracts.
//!
//! Ensures threat-intelligence-derived candidate rules can ONLY reference verified FDAI ontology
//! symbols (`SecurityNodeKind`, `SecurityRelation`, `ActivitySignalKind`, verified Azure ARM
//! resource types, valid MITRE ATT&CK/ATLAS IDs) with strictly bounded depth (`<= 3`), node count
//! (`<= 8`), zero regexes, zero loops, and mandatory Shadow -> HIL promotion boundaries.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use serde::{Deserialize, Serialize};

use crate::subscription_security::{
    ActivitySignalKind, AttackPathSeverity, SecurityNodeKind, SecurityRelation,
};

pub const THREAT_PATTERN_AST_SCHEMA_VERSION: &str = "1.0.0";
pub const MAX_AST_DEPTH: usize = 3;
pub const MAX_AST_NODES: usize = 8;
pub const MAX_ACTIVE_DYNAMIC_RULES: usize = 64;
pub const MAX_TIME_WINDOW_MS: i64 = 86_400_000;

/// Verified closed-vocabulary Azure ARM resource types permitted in dynamic threat pattern ASTs.
pub const ALLOWED_ARM_RESOURCE_TYPES: &[&str] = &[
    "microsoft.cognitiveservices/accounts",
    "microsoft.cognitiveservices/accounts/deployments",
    "microsoft.compute/virtualmachines",
    "microsoft.compute/virtualmachinescalesets",
    "microsoft.containerservice/managedclusters",
    "microsoft.containerservice/managedclusters/agentpools",
    "microsoft.containerregistry/registries",
    "microsoft.keyvault/vaults",
    "microsoft.keyvault/vaults/keys",
    "microsoft.storage/storageaccounts",
    "microsoft.storage/storageaccounts/blobservices",
    "microsoft.documentdb/databaseaccounts",
    "microsoft.dbforpostgresql/flexibleservers",
    "microsoft.sql/servers",
    "microsoft.recoveryservices/vaults",
    "microsoft.operationalinsights/workspaces",
    "microsoft.network/networksecuritygroups",
    "microsoft.network/natgateways",
    "microsoft.network/virtualnetworks",
    "microsoft.network/virtualnetworks/virtualnetworkpeerings",
    "microsoft.network/privateendpoints",
    "microsoft.authorization/policyassignments",
    "microsoft.authorization/policyexemptions",
    "microsoft.authorization/roledefinitions",
    "microsoft.authorization/roleassignments",
    "microsoft.authorization/locks",
    "microsoft.quota/quotas",
    "microsoft.saas/resources",
    "microsoft.logic/workflows",
    "microsoft.web/sites",
    "microsoft.app/containerapps",
    "microsoft.app/managedenvironments",
    "microsoft.automation/automationaccounts",
    "microsoft.machinelearningservices/workspaces",
    "microsoft.batch/batchaccounts/pools",
    "microsoft.managedidentity/userassignedidentities",
];

#[must_use]
pub fn is_verified_arm_resource_type(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    ALLOWED_ARM_RESOURCE_TYPES.contains(&low.as_str())
}

/// Pure-ASCII deterministic validator for MITRE ATT&CK (`T1xxx[.xxx]`) and ATLAS (`AML.Txxxx[.xxx]`) IDs.
#[must_use]
pub fn is_valid_mitre_technique_id(raw: &str) -> bool {
    let s = raw.trim();
    let rest = if let Some(r) = s.strip_prefix("AML.T") {
        r
    } else if let Some(r) = s.strip_prefix('T') {
        r
    } else {
        return false;
    };
    let mut parts = rest.split('.');
    let Some(main) = parts.next() else {
        return false;
    };
    if main.len() != 4 || !main.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    match parts.next() {
        None => true,
        Some(sub) => {
            parts.next().is_none()
                && sub.len() == 3
                && sub.bytes().all(|b| b.is_ascii_digit())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreatSourceTier {
    Tier1Authority,
    Tier2MediaOrResearch,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreatProvenanceSource {
    pub source_domain: String,
    pub source_url: String,
    pub tier: ThreatSourceTier,
    pub title: String,
    pub published_at_iso: String,
    pub content_sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnlessInhibitorKind {
    ApprovedChangeWindow,
    TrustedAzureBackupActor,
    SignedCiCdPipeline,
    BudgetApprovedTag,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ThreatPredicateNode {
    All {
        children: Vec<ThreatPredicateNode>,
    },
    Any {
        children: Vec<ThreatPredicateNode>,
    },
    SignalCountAtLeast {
        kind: ActivitySignalKind,
        min_count: usize,
        within_window_ms: i64,
        min_anomaly_score_x100: u32,
    },
    NodeKindMatches {
        kind: SecurityNodeKind,
        require_public_exposure: bool,
        require_local_auth: bool,
    },
    ArmResourceTypePresent {
        arm_resource_type: String,
    },
    EdgeRelationPresent {
        relation: SecurityRelation,
    },
    KillchainStageCountAtLeast {
        min_distinct_stages: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DynamicRuleStatus {
    Shadow,
    Active,
    AutoDemoted,
    Rejected,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PantheonDeliberationReceipt {
    pub proposer_agent: String,
    pub causal_verifier_agent: String,
    pub redteam_challenger_agent: String,
    pub coverage_gap_confirmed: bool,
    pub pearl_rung3_action: String,
    pub summary_en: String,
    pub summary_ko: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclarativeThreatPatternAst {
    pub schema_version: String,
    pub pattern_id: String,
    pub title_en: String,
    pub title_ko: String,
    pub severity: AttackPathSeverity,
    pub mitre_techniques: Vec<String>,
    pub recommended_action_type: String,
    pub root_predicate: ThreatPredicateNode,
    #[serde(default)]
    pub unless_inhibitors: Vec<UnlessInhibitorKind>,
    pub autonomy_mode: String,
    pub requires_hil_approval: bool,
    #[serde(default)]
    pub provenance_sources: Vec<ThreatProvenanceSource>,
}

fn validate_predicate_bounded(
    node: &ThreatPredicateNode,
    depth: usize,
    total_nodes: &mut usize,
) -> Result<(), &'static str> {
    if depth > MAX_AST_DEPTH {
        return Err("ast_depth_exceeds_maximum_3");
    }
    *total_nodes = total_nodes.saturating_add(1);
    if *total_nodes > MAX_AST_NODES {
        return Err("ast_node_count_exceeds_maximum_8");
    }
    match node {
        ThreatPredicateNode::All { children } | ThreatPredicateNode::Any { children } => {
            if children.is_empty() {
                return Err("ast_composite_node_must_not_be_empty");
            }
            for child in children {
                validate_predicate_bounded(child, depth + 1, total_nodes)?;
            }
            Ok(())
        }
        ThreatPredicateNode::SignalCountAtLeast {
            min_count,
            within_window_ms,
            ..
        } => {
            if *min_count == 0 || *min_count > 10_000 {
                return Err("ast_signal_min_count_out_of_bounds");
            }
            if *within_window_ms <= 0 || *within_window_ms > MAX_TIME_WINDOW_MS {
                return Err("ast_signal_window_out_of_bounds");
            }
            Ok(())
        }
        ThreatPredicateNode::ArmResourceTypePresent { arm_resource_type } => {
            if !is_verified_arm_resource_type(arm_resource_type) {
                return Err("ast_unverified_arm_resource_type_rejected");
            }
            Ok(())
        }
        ThreatPredicateNode::KillchainStageCountAtLeast { min_distinct_stages } => {
            if !(2..=5).contains(min_distinct_stages) {
                return Err("ast_killchain_stages_must_be_2_to_5");
            }
            Ok(())
        }
        ThreatPredicateNode::NodeKindMatches { .. }
        | ThreatPredicateNode::EdgeRelationPresent { .. } => Ok(()),
    }
}

fn is_safe_pattern_id(raw: &str) -> bool {
    let s = raw.trim();
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn contains_forbidden_regex_or_control(raw: &str) -> bool {
    raw.chars().any(char::is_control)
        || raw.contains("(?")
        || raw.contains(".*")
        || raw.contains(".+")
        || raw.contains("\\d+")
}

impl DeclarativeThreatPatternAst {
    /// Fail-closed closed-vocabulary schema validation preventing hallucinations, regex/ReDoS
    /// payloads, unbounded recursion, and unauthorized autonomy escalation.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema_version != THREAT_PATTERN_AST_SCHEMA_VERSION {
            return Err("unsupported_ast_schema_version");
        }
        if !is_safe_pattern_id(&self.pattern_id) {
            return Err("invalid_pattern_id");
        }
        if self.title_en.trim().is_empty()
            || self.title_ko.trim().is_empty()
            || contains_forbidden_regex_or_control(&self.title_en)
            || contains_forbidden_regex_or_control(&self.title_ko)
        {
            return Err("invalid_or_unsafe_pattern_title");
        }
        if self.mitre_techniques.is_empty()
            || !self
                .mitre_techniques
                .iter()
                .all(|t| is_valid_mitre_technique_id(t))
        {
            return Err("invalid_mitre_technique_id");
        }
        if !self.recommended_action_type.starts_with("remediate.")
            && !self.recommended_action_type.starts_with("tool.")
        {
            return Err("unverified_recommended_action_type");
        }
        if self.autonomy_mode != "shadow" || !self.requires_hil_approval {
            return Err("dynamic_rule_must_start_in_shadow_with_hil_approval");
        }
        let mut total_nodes = 0_usize;
        validate_predicate_bounded(&self.root_predicate, 1, &mut total_nodes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_valid_ast() -> DeclarativeThreatPatternAst {
        DeclarativeThreatPatternAst {
            schema_version: String::from(THREAT_PATTERN_AST_SCHEMA_VERSION),
            pattern_id: String::from("ti-ast-cmk-exfil-01"),
            title_en: String::from("BYOK CMK tamper paired with backup sabotage"),
            title_ko: String::from("BYOK CMK 변조 및 백업 무력화 연쇄"),
            severity: AttackPathSeverity::Critical,
            mitre_techniques: vec![String::from("T1486"), String::from("AML.T0051.001")],
            recommended_action_type: String::from("tool.file-security-followup"),
            root_predicate: ThreatPredicateNode::All {
                children: vec![
                    ThreatPredicateNode::ArmResourceTypePresent {
                        arm_resource_type: String::from("Microsoft.RecoveryServices/vaults"),
                    },
                    ThreatPredicateNode::SignalCountAtLeast {
                        kind: ActivitySignalKind::CloudCmkOrCryptoTampered,
                        min_count: 1,
                        within_window_ms: 600_000,
                        min_anomaly_score_x100: 400,
                    },
                ],
            },
            unless_inhibitors: vec![UnlessInhibitorKind::TrustedAzureBackupActor],
            autonomy_mode: String::from("shadow"),
            requires_hil_approval: true,
            provenance_sources: Vec::new(),
        }
    }

    #[test]
    fn closed_vocabulary_ast_accepts_valid_spec_and_rejects_hallucinations_regex_and_depth_overflow() {
        assert!(sample_valid_ast().validate().is_ok());

        // 1. Hallucinated fake Azure ARM resource type -> rejected!
        let mut bad_arm = sample_valid_ast();
        bad_arm.root_predicate = ThreatPredicateNode::ArmResourceTypePresent {
            arm_resource_type: String::from("Microsoft.HallucinatedAI/magicVaults"),
        };
        assert_eq!(
            bad_arm.validate(),
            Err("ast_unverified_arm_resource_type_rejected")
        );

        // 2. Invalid MITRE ID -> rejected!
        let mut bad_mitre = sample_valid_ast();
        bad_mitre.mitre_techniques = vec![String::from("T999999-FAKE")];
        assert_eq!(bad_mitre.validate(), Err("invalid_mitre_technique_id"));

        // 3. Regex injection in title -> rejected!
        let mut bad_regex = sample_valid_ast();
        bad_regex.title_en = String::from("Match (?:a+)+.*");
        assert_eq!(bad_regex.validate(), Err("invalid_or_unsafe_pattern_title"));

        // 4. Depth > 3 -> rejected!
        let mut deep = sample_valid_ast();
        deep.root_predicate = ThreatPredicateNode::All {
            children: vec![ThreatPredicateNode::All {
                children: vec![ThreatPredicateNode::All {
                    children: vec![ThreatPredicateNode::EdgeRelationPresent {
                        relation: SecurityRelation::CanMutateRbac,
                    }],
                }],
            }],
        };
        assert_eq!(deep.validate(), Err("ast_depth_exceeds_maximum_3"));

        // 5. Bypassing shadow/HIL -> rejected!
        let mut bad_auto = sample_valid_ast();
        bad_auto.autonomy_mode = String::from("enforce");
        assert_eq!(
            bad_auto.validate(),
            Err("dynamic_rule_must_start_in_shadow_with_hil_approval")
        );
    }
}
