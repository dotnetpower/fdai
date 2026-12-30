// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Subscription guard outcomes judged from the ARM properties in the live inventory.
//!
//! Only signatures whose evidence the inventory really holds get an outcome. A property that was
//! not collected abstains, and a signature with no evidence at all stays not evaluated and says
//! why, so a rule never looks compliant because nothing looked at it.

use super::catalog_documents::{load_governance_ontology_index, GovernanceOntologyIndex};
use super::rules_evaluation::SubscriptionShieldLiveRuleOutcome;
use crate::db::{cell_i64, cell_str, DbHandle};
use fdai_contracts::subscription_security::SecurityNode;
use serde_json::Value;
use std::collections::HashMap;

pub(super) type ShieldOutcomes = HashMap<String, SubscriptionShieldLiveRuleOutcome>;

const MAX_VIOLATED_SAMPLES: usize = 200;

/// Workload types that can carry user-assigned identities, all collected with their links.
const IDENTITY_WORKLOAD_TYPES: &[&str] = &[
    "compute.vm",
    "compute.vm-scale-set",
    "compute.container-app",
    "compute.function",
    "compute.web-app",
    "kubernetes-cluster",
];

/// The ARM `properties` object inside a collected inventory record. `None` when the collector
/// stored none, for example because the record was cut to its size limit.
fn observed_arm_properties(record: &Value) -> Option<&Value> {
    record
        .get("properties")
        .filter(|p| p.as_object().is_some_and(|o| !o.is_empty()))
}

/// Whether Key Vault purge protection is on. ARM leaves the property out when it is off.
fn purge_protection_enabled(resource_type: &str, arm: &Value) -> Option<bool> {
    (resource_type == "secret-store").then(|| {
        arm.get("enablePurgeProtection")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    })
}

/// Whether the resource accepts a password, shared key, or local admin account.
fn local_auth_enabled(resource_type: &str, arm: &Value) -> Option<bool> {
    let flag = |key: &str| arm.get(key).and_then(Value::as_bool);
    match resource_type {
        "secret-store" => flag("enableRbacAuthorization").map(|rbac| !rbac),
        // Azure allows shared keys, API keys, and local accounts until they are turned off.
        "object-storage" => Some(flag("allowSharedKeyAccess").unwrap_or(true)),
        "llm-endpoint" => Some(!flag("disableLocalAuth").unwrap_or(false)),
        "kubernetes-cluster" => Some(!flag("disableLocalAccounts").unwrap_or(false)),
        "container-registry" => flag("adminUserEnabled"),
        "postgresql-server" => arm
            .pointer("/authConfig/passwordAuth")
            .and_then(Value::as_str)
            .map(|v| v.eq_ignore_ascii_case("Enabled")),
        _ => None,
    }
}

/// Whether a workspace stops ingesting logs after a daily quota. ARM reports `-1` for no cap.
fn daily_log_quota_capped(resource_type: &str, arm: &Value) -> Option<bool> {
    if resource_type != "log-workspace" {
        return None;
    }
    arm.pointer("/workspaceCapping/dailyQuotaGb")
        .and_then(Value::as_f64)
        .map(|quota| quota > 0.0)
}

fn trusted_launch_enabled(resource_type: &str, arm: &Value) -> Option<bool> {
    (resource_type == "compute.vm").then(|| {
        arm.pointer("/securityProfile/securityType")
            .and_then(Value::as_str)
            .is_some_and(|v| {
                v.eq_ignore_ascii_case("TrustedLaunch") || v.eq_ignore_ascii_case("ConfidentialVM")
            })
    })
}

pub(super) fn is_runner_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("runner") || low.contains("ci-worker")
}

pub(super) fn is_evidence_store_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    ["audit", "log", "evidence", "tfstate"]
        .iter()
        .any(|word| low.contains(word))
}

/// Copies what the collected record proves onto a security screen node, so that screen and the
/// rule outcomes read the same evidence. `props` is the stored resource, which keeps the ARM
/// properties two levels down.
pub(super) fn apply_observed_properties(node: &mut SecurityNode, resource_type: &str, props: &Value) {
    let Some(arm) = props.get("properties").and_then(observed_arm_properties) else {
        return;
    };
    if let Some(purge) = purge_protection_enabled(resource_type, arm) {
        node.purge_protection_enabled = purge;
    }
    if let Some(local_auth) = local_auth_enabled(resource_type, arm) {
        node.local_auth_enabled = local_auth;
    }
    if let Some(trusted) = trusted_launch_enabled(resource_type, arm) {
        node.trusted_launch_enabled = trusted;
    }
    if let Some(capped) = daily_log_quota_capped(resource_type, arm) {
        node.daily_log_quota_capped = capped;
    }
    if let Some(open) = super::public_exposure::open_to_internet(resource_type, arm) {
        node.public_network_access_enabled = open;
        // Blobs that may be shared without a sign-in need no further step.
        node.is_internet_exposed = open
            && resource_type == "object-storage"
            && arm["allowBlobPublicAccess"].as_bool() == Some(true);
    }
}

/// Whether an inventory link binds a user-assigned identity to a workload. The collector stores
/// the binding as a plain `depends_on` link, so the types at both ends decide.
pub(super) fn is_identity_binding(link_type: &str, from_type: &str, to_type: &str) -> bool {
    link_type == "depends_on"
        && to_type == "managed-identity"
        && IDENTITY_WORKLOAD_TYPES.contains(&from_type)
}

/// Whether AKS egress is forced through a user-defined route instead of going straight out.
fn egress_is_controlled(arm: &Value) -> Option<bool> {
    arm.pointer("/networkProfile/outboundType")
        .and_then(Value::as_str)
        .map(|v| {
            ["userDefinedRouting", "none", "block"]
                .iter()
                .any(|ok| v.eq_ignore_ascii_case(ok))
        })
}

/// Whether the account-level immutability policy is locked. A container can hold its own policy,
/// which the inventory does not collect, so an account without one is not a violation.
fn worm_is_locked(arm: &Value) -> Option<bool> {
    arm.pointer("/immutableStorageWithVersioning/immutabilityPolicy/state")
        .and_then(Value::as_str)
        .map(|v| v.eq_ignore_ascii_case("Locked"))
}

#[derive(Default)]
pub(super) struct Tally {
    outcome: SubscriptionShieldLiveRuleOutcome,
}

impl Tally {
    pub(super) fn add(&mut self, resource_id: &str, meets_rule: Option<bool>) {
        match meets_rule {
            Some(true) => self.outcome.compliant += 1,
            Some(false) => {
                self.outcome.violated += 1;
                if self.outcome.sample_violated_resources.len() < MAX_VIOLATED_SAMPLES {
                    self.outcome
                        .sample_violated_resources
                        .push(resource_id.to_string());
                }
            }
            None => self.outcome.abstained += 1,
        }
    }

    /// `None` when no resource was in scope, so the rule has no evidence either way.
    pub(super) fn finish(mut self, observed_at_ms: i64) -> Option<SubscriptionShieldLiveRuleOutcome> {
        let decided = self.outcome.violated + self.outcome.compliant;
        self.outcome.total_evaluated = decided + self.outcome.abstained;
        self.outcome.evaluated = self.outcome.total_evaluated > 0;
        self.outcome.observed_at_ms = observed_at_ms;
        self.outcome.evaluated.then_some(self.outcome)
    }
}

/// Judges every signature the inventory can answer. `identity_counts` holds the user-assigned
/// identities per workload, or `None` when the links could not be read.
pub(super) fn evaluate_shield_signatures(
    index: &GovernanceOntologyIndex,
    identity_counts: Option<&HashMap<String, i64>>,
) -> ShieldOutcomes {
    let mut tallies: HashMap<&'static str, Tally> = HashMap::new();
    let mut add = |signature: &'static str, id: &str, meets_rule: Option<bool>| {
        tallies.entry(signature).or_default().add(id, meets_rule);
    };

    for (position, resource) in index.resources.iter().enumerate() {
        let kind = resource.resource_type_low.trim();
        let id = resource.id.as_str();
        let arm = index
            .live_props
            .get(&position)
            .and_then(observed_arm_properties);

        match kind {
            "secret-store" => {
                // Purge protection alone does not meet the rule: the delete lock is not collected.
                let purge = arm.and_then(|a| purge_protection_enabled(kind, a));
                add("AP-02", id, purge.filter(|on| !on));
            }
            "kubernetes-cluster" => add("AP-06", id, arm.and_then(egress_is_controlled)),
            "log-workspace" => add(
                "AP-08",
                id,
                arm.and_then(|a| daily_log_quota_capped(kind, a))
                    .map(|capped| !capped),
            ),
            "object-storage" if is_evidence_store_name(&resource.name) => {
                add("AP-09", id, arm.and_then(worm_is_locked));
            }
            "compute.vm" if is_runner_name(&resource.name) => {
                add("AP-10", id, arm.and_then(|a| trusted_launch_enabled(kind, a)));
            }
            _ => {}
        }
        if matches!(
            kind,
            "secret-store"
                | "object-storage"
                | "postgresql-server"
                | "container-registry"
                | "llm-endpoint"
                | "kubernetes-cluster"
        ) {
            let local = arm.and_then(|a| local_auth_enabled(kind, a));
            add("AP-07", id, local.map(|on| !on));
        }
        if let Some(counts) = identity_counts {
            if IDENTITY_WORKLOAD_TYPES.contains(&kind) {
                add("AP-05", id, Some(counts.get(id).copied().unwrap_or(0) < 2));
            }
        }
    }

    let observed_at_ms = i64::try_from(index.latest_updated_secs)
        .unwrap_or(0)
        .saturating_mul(1000);
    tallies
        .into_iter()
        .filter_map(|(signature, tally)| {
            Some((signature.to_string(), tally.finish(observed_at_ms)?))
        })
        .collect()
}

pub(super) async fn load_inventory_shield_outcomes(db: &DbHandle) -> ShieldOutcomes {
    let identity_sql = "SELECT l.from_id, COUNT(DISTINCT l.to_id) \
         FROM ontology_link l JOIN ontology_resource t ON t.id = l.to_id \
         WHERE l.link_type = 'depends_on' AND t.properties->>'type' = 'managed-identity' \
         GROUP BY l.from_id";
    // The attack paths of the security screen decide the rules about paths.
    let (index, identity_rows, shield) = tokio::join!(
        load_governance_ontology_index(db),
        db.query_single_readonly(identity_sql),
        crate::domains::governance::load_live_subscription_shield_cached(db),
    );
    if !index.db_measured {
        return ShieldOutcomes::new();
    }
    let identity_counts = identity_rows.ok().map(|result| {
        result
            .rows
            .iter()
            .map(|row| (cell_str(row, 0), cell_i64(row, 1).unwrap_or(0)))
            .collect::<HashMap<String, i64>>()
    });
    let mut outcomes = evaluate_shield_signatures(&index, identity_counts.as_ref());
    overlay_shield_outcomes(&mut outcomes, &super::parse_operator_shield_outcomes(&shield));
    outcomes
}

/// Puts the outcomes another evaluator reported over `base`. An entry that was not evaluated
/// never hides one that was.
pub(super) fn overlay_shield_outcomes(base: &mut ShieldOutcomes, reported: &ShieldOutcomes) {
    for (signature, outcome) in reported {
        if outcome.evaluated || !base.contains_key(signature) {
            base.insert(signature.clone(), outcome.clone());
        }
    }
}

/// Why a signature has no outcome, in words for the rule list and detail.
pub(super) fn not_evaluated_reason_ko(signature: &str) -> &'static str {
    match signature {
        "AP-01" | "AP-03" => {
            "구독의 공격 경로를 아직 계산하지 못해 판정할 수 없습니다."
        }
        "AP-11" => {
            "보호 설정을 끌 수 있는 권한을 아직 계산하지 않아 판정할 수 없습니다."
        }
        "AP-04" => {
            "구독의 Defender for Cloud 요금제와 Azure Policy 할당을 아직 수집하지 않아 판정할 수 없습니다."
        }
        "AP-02" | "AP-05" | "AP-06" | "AP-07" | "AP-08" | "AP-09" | "AP-10" => {
            "인벤토리에 이 규칙이 판정할 대상 리소스가 없거나 아직 수집되지 않았습니다."
        }
        _ => {
            "로그인·감사·활동 신호를 읽는 별도 탐지기가 판정하는 규칙이며, 그 결과가 아직 이 화면으로 전달되지 않았습니다."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::catalog_documents::ObservedOntologyResource;
    use super::*;
    use serde_json::json;

    fn index(items: &[(&str, &str, Value)]) -> GovernanceOntologyIndex {
        let mut out = GovernanceOntologyIndex {
            latest_updated_secs: 1_796_000_000,
            db_measured: true,
            ..Default::default()
        };
        for (position, (id, kind, arm)) in items.iter().enumerate() {
            out.by_id.insert((*id).to_string(), position);
            out.live_props
                .insert(position, json!({ "name": id, "properties": arm }));
            out.resources.push(ObservedOntologyResource {
                id: (*id).to_string(),
                name: (*id).to_string(),
                resource_type: (*kind).to_string(),
                resource_type_low: (*kind).to_string(),
                resource_group: "rg-test".to_string(),
                subscription_id: "sub-test".to_string(),
            });
        }
        out
    }

    fn counts(outcomes: &ShieldOutcomes, signature: &str) -> Option<(u64, u64, u64)> {
        outcomes
            .get(signature)
            .map(|o| (o.violated, o.compliant, o.abstained))
    }

    #[test]
    fn each_property_rule_separates_violation_compliance_and_missing_evidence() {
        let idx = index(&[
            ("kv-off", "secret-store", json!({ "enableRbacAuthorization": true })),
            (
                "kv-on",
                "secret-store",
                json!({ "enablePurgeProtection": true, "enableRbacAuthorization": false }),
            ),
            ("st-default", "object-storage", json!({ "accessTier": "Hot" })),
            ("st-closed", "object-storage", json!({ "allowSharedKeyAccess": false })),
            ("pg-unknown", "postgresql-server", json!({ "version": "16" })),
            (
                "aks-open",
                "kubernetes-cluster",
                json!({ "networkProfile": { "outboundType": "loadBalancer" }, "disableLocalAccounts": true }),
            ),
            (
                "aks-routed",
                "kubernetes-cluster",
                json!({ "networkProfile": { "outboundType": "userDefinedRouting" }, "disableLocalAccounts": true }),
            ),
            ("law-capped", "log-workspace", json!({ "workspaceCapping": { "dailyQuotaGb": 1.0 } })),
            ("law-open", "log-workspace", json!({ "workspaceCapping": { "dailyQuotaGb": -1.0 } })),
            ("law-unknown", "log-workspace", json!({ "retentionInDays": 30 })),
            ("st-audit", "object-storage", json!({ "allowSharedKeyAccess": false })),
            (
                "st-evidence",
                "object-storage",
                json!({ "allowSharedKeyAccess": false,
                    "immutableStorageWithVersioning": { "immutabilityPolicy": { "state": "Unlocked" } } }),
            ),
            ("vm-runner-old", "compute.vm", json!({ "hardwareProfile": {} })),
            (
                "vm-runner-new",
                "compute.vm",
                json!({ "securityProfile": { "securityType": "TrustedLaunch" } }),
            ),
            ("vm-app", "compute.vm", json!({ "hardwareProfile": {} })),
        ]);
        let out = evaluate_shield_signatures(&idx, None);

        // The lock is not collected, so purge protection alone abstains instead of passing.
        assert_eq!(counts(&out, "AP-02"), Some((1, 0, 1)));
        assert_eq!(counts(&out, "AP-06"), Some((1, 1, 0)));
        // kv-on (access policies) and st-default (shared key on by default) break the rule.
        assert_eq!(counts(&out, "AP-07"), Some((2, 6, 1)));
        assert_eq!(counts(&out, "AP-08"), Some((1, 1, 1)));
        assert_eq!(counts(&out, "AP-09"), Some((1, 0, 1)));
        // vm-app is no runner, so the runner rule does not judge it.
        assert_eq!(counts(&out, "AP-10"), Some((1, 1, 0)));
        assert_eq!(
            out["AP-08"].sample_violated_resources,
            vec!["law-capped".to_string()]
        );
        assert_eq!(out["AP-08"].observed_at_ms, 1_796_000_000_000);
    }

    #[test]
    fn a_record_without_arm_properties_is_never_judged() {
        let mut idx = index(&[
            ("kv-cut", "secret-store", json!({})),
            ("st-cut", "object-storage", json!({})),
        ]);
        idx.live_props.insert(0, json!({ "_truncated": true }));
        idx.live_props.remove(&1);
        let out = evaluate_shield_signatures(&idx, None);
        assert_eq!(counts(&out, "AP-02"), Some((0, 0, 1)));
        assert_eq!(counts(&out, "AP-07"), Some((0, 0, 2)));
    }

    #[test]
    fn identity_rule_needs_the_links_to_be_read() {
        let idx = index(&[
            ("app-two", "compute.container-app", json!({ "a": 1 })),
            ("app-one", "compute.container-app", json!({ "a": 1 })),
            ("app-none", "compute.container-app", json!({ "a": 1 })),
        ]);
        assert!(!evaluate_shield_signatures(&idx, None).contains_key("AP-05"));
        let links = HashMap::from([("app-two".to_string(), 2), ("app-one".to_string(), 1)]);
        let out = evaluate_shield_signatures(&idx, Some(&links));
        assert_eq!(counts(&out, "AP-05"), Some((1, 2, 0)));
    }

    #[test]
    fn signatures_without_evidence_stay_out_and_explain_why() {
        let out = evaluate_shield_signatures(&index(&[("vnet", "network.vnet", json!({ "a": 1 }))]), None);
        assert!(out.is_empty());
        for signature in ["AP-01", "AP-04", "AP-08", "AP-17", "INV-01", "ENTRA-01", "SC-01", "MCP-01"] {
            assert!(!not_evaluated_reason_ko(signature).is_empty());
        }
    }

    #[test]
    fn the_security_screen_reads_the_same_collected_properties() {
        use super::super::document_causal_distiller::map_ontology_resource_to_security_node as map;
        // The stored shape: identity fields, then the collected record, then its ARM properties.
        let stored = |arm: Value| json!({ "type": "x", "properties": { "name": "n", "properties": arm } });
        let node = |name: &str, kind: &str, arm: Value| map(name, name, kind, "rg", &stored(arm));

        let vault = node("kv", "secret-store", json!({ "enableRbacAuthorization": false }));
        assert!(!vault.purge_protection_enabled);
        assert!(vault.local_auth_enabled);
        let safe = node(
            "kv",
            "secret-store",
            json!({ "enablePurgeProtection": true, "enableRbacAuthorization": true }),
        );
        assert!(safe.purge_protection_enabled);
        assert!(!safe.local_auth_enabled);
        let logs = node("law", "log-workspace", json!({ "workspaceCapping": { "dailyQuotaGb": 2 } }));
        assert!(logs.daily_log_quota_capped);
        assert!(!node("ci-runner", "compute.vm", json!({ "hardwareProfile": {} })).trusted_launch_enabled);

        // A record cut to its size limit holds no properties, so it raises no finding.
        let cut = map("kv", "kv", "secret-store", "rg", &json!({ "properties": { "_truncated": true } }));
        assert!(cut.purge_protection_enabled);
        assert!(!cut.local_auth_enabled);
    }

    #[test]
    fn only_a_workload_to_identity_link_is_an_identity_binding() {
        assert!(is_identity_binding("depends_on", "compute.vm", "managed-identity"));
        assert!(!is_identity_binding("depends_on", "compute.vm", "disk"));
        assert!(!is_identity_binding("contains", "compute.vm", "managed-identity"));
        assert!(!is_identity_binding("depends_on", "resource-group", "managed-identity"));
    }

    #[test]
    fn a_report_speaks_only_for_the_rules_it_names() {
        let parsed = super::super::parse_operator_shield_outcomes(&json!({
            "evaluated": true,
            "total_resources": 40,
            "outcomes_by_signature": { "AP-07": { "evaluated": true, "violated": 2 } }
        }));
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed["AP-07"].violated, 2);
    }

    #[test]
    fn a_matched_resource_is_compliant_only_when_every_one_was_judged() {
        let idx = index(&[("kv-a", "secret-store", json!({ "a": 1 }))]);
        let verdict = |violated: i64, compliant: i64, abstained: i64| {
            let evidence = super::super::catalog_documents::build_observation_evidence_json(
                &idx,
                &["secret-store".to_string()],
                true,
                &[],
                &[],
                &[],
                violated,
                compliant,
                abstained,
                "test",
                1,
                10,
                None,
            );
            evidence["matched_resources"][0]["verdict"].clone()
        };
        assert_eq!(verdict(0, 1, 0), "compliant");
        assert_eq!(verdict(0, 1, 1), "observed");
        assert_eq!(verdict(0, 0, 1), "observed");
        assert_eq!(verdict(0, 0, 0), "observed");
    }

    #[test]
    fn a_reported_outcome_wins_only_when_it_was_evaluated() {
        let outcome = |evaluated, violated| SubscriptionShieldLiveRuleOutcome {
            evaluated,
            violated,
            ..Default::default()
        };
        let mut base = HashMap::from([
            ("AP-07".to_string(), outcome(true, 2)),
            ("AP-08".to_string(), outcome(true, 1)),
        ]);
        let reported = HashMap::from([
            ("AP-07".to_string(), outcome(false, 0)),
            ("AP-08".to_string(), outcome(true, 4)),
            ("AP-12".to_string(), outcome(true, 1)),
        ]);
        overlay_shield_outcomes(&mut base, &reported);
        assert_eq!(base["AP-07"].violated, 2);
        assert_eq!(base["AP-08"].violated, 4);
        assert_eq!(base["AP-12"].violated, 1);
    }
}
