// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a recorded incident violates and on which resource, read from the entry that opened it.
//!
//! The dashboard drawer states the rule, the resource, and the recorded reason. Every fact that
//! the entry does not hold stays empty, so the drawer can say that it was not collected.

use super::{infer_resource_type_from_ref, resource_icon_for};
use serde_json::{json, Map, Value};

const MAX_AFFECTED_NAMES: usize = 20;
const UNKNOWN_TARGET_ICON: &str = "/azure-icons/resource-graph.svg";

fn entry_text<'a>(entry: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .filter_map(|key| entry.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .find(|text| !text.is_empty())
        .unwrap_or("")
}

fn text_or_null(text: &str) -> Value {
    if text.is_empty() {
        Value::Null
    } else {
        json!(text)
    }
}

/// `scope-<hash>` or `/subscriptions/<id>` with nothing below it names a whole subscription.
fn is_subscription_ref(target_ref: &str) -> bool {
    let bare = target_ref.trim_matches('/');
    match bare.split_once('/') {
        None => bare.starts_with("scope-"),
        Some((head, rest)) => head.eq_ignore_ascii_case("subscriptions") && !rest.contains('/'),
    }
}

/// `inventory.upsert` writes `resource-group`; Azure resource IDs write `resourceGroups`.
fn resource_group_of(target_ref: &str) -> &str {
    let parts: Vec<&str> = target_ref.split('/').collect();
    parts
        .windows(2)
        .find(|pair| {
            pair[0].eq_ignore_ascii_case("resource-group")
                || pair[0].eq_ignore_ascii_case("resourcegroups")
        })
        .map_or("", |pair| pair[1].trim())
}

/// `resource:compute/vm/<name>` carries its type in the path; provider paths are inferred.
fn resource_type_of(target_ref: &str) -> String {
    if let Some(local) = target_ref.strip_prefix("resource:") {
        if !local.contains("/providers/") {
            return local
                .rsplit_once('/')
                .map(|(kind, _)| kind.replace('/', "."))
                .unwrap_or_default();
        }
    }
    infer_resource_type_from_ref(target_ref, "")
}

fn is_reason_code(text: &str) -> bool {
    text.contains('_')
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | ':' | '-'))
}

/// Splits trailing `(...)` groups off a recorded title: `"a (b) (c)"` becomes `("a", ["b", "c"])`.
fn split_trailing_groups(title: &str) -> (&str, Vec<&str>) {
    let mut rest = title.trim();
    let mut groups = Vec::new();
    while let Some(body) = rest.strip_suffix(')') {
        let Some(open) = body.rfind(" (") else { break };
        groups.push(body[open + 2..].trim());
        rest = body[..open].trim_end();
    }
    groups.reverse();
    (rest, groups)
}

/// The recorded sentence without the rule ID and the resource name that the drawer already shows.
fn recorded_statement<'a>(head: &'a str, rule_id: &str, resource: &str) -> &'a str {
    let without_rule = head
        .strip_prefix(rule_id)
        .filter(|_| !rule_id.is_empty())
        .map_or(head, |rest| {
            rest.trim_start_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '—' | '–'))
        });
    if without_rule == resource || without_rule.starts_with("Azure Policy NonCompliant:") {
        ""
    } else {
        without_rule
    }
}

fn affected_names(summary: &str) -> Vec<&str> {
    summary
        .split_once("Affected resources (")
        .and_then(|(_, rest)| rest.split_once("):"))
        .map(|(_, names)| names.split('|').next().unwrap_or(""))
        .map(|names| {
            names
                .split(',')
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .take(MAX_AFFECTED_NAMES)
                .collect()
        })
        .unwrap_or_default()
}

/// Builds the drawer facts of one incident from its opening history entry.
pub(super) fn incident_facts(entry: &Value) -> Map<String, Value> {
    let target_ref = entry_text(entry, &["target_ref", "resource_id", "resource_ref"]);
    let rule_id = entry_text(entry, &["rule_id"]);
    let title = entry_text(entry, &["title"]);
    let whole_subscription = is_subscription_ref(target_ref);
    let resource = if whole_subscription {
        ""
    } else {
        target_ref
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
    };
    let resource_type = if whole_subscription {
        "subscription".to_string()
    } else {
        resource_type_of(target_ref)
    };
    let (head, groups) = split_trailing_groups(title);
    let reason = groups
        .iter()
        .copied()
        .find(|group| is_reason_code(group) && *group != resource)
        .unwrap_or("");
    let counted = groups.iter().find_map(|group| {
        group
            .strip_suffix(" resources")
            .or_else(|| group.strip_suffix(" resource"))
            .and_then(|count| count.trim().parse::<u64>().ok())
    });
    let affected_count = entry
        .get("affected_resource_count")
        .and_then(Value::as_u64)
        .or(counted)
        .or((!resource.is_empty()).then_some(1));
    let icon = if resource_type.is_empty() {
        UNKNOWN_TARGET_ICON
    } else {
        resource_icon_for(&resource_type, target_ref, "Resource")
    };

    let mut facts = Map::new();
    facts.insert("title".into(), text_or_null(title));
    facts.insert(
        "statement".into(),
        text_or_null(recorded_statement(head, rule_id, resource)),
    );
    facts.insert("rule_id".into(), text_or_null(rule_id));
    facts.insert("reason".into(), text_or_null(reason));
    facts.insert("target_ref".into(), text_or_null(target_ref));
    facts.insert("affected_resource".into(), text_or_null(resource));
    facts.insert(
        "affected_names".into(),
        json!(affected_names(entry_text(entry, &["summary"]))),
    );
    facts.insert("affected_count".into(), json!(affected_count));
    facts.insert("resource_type".into(), text_or_null(&resource_type));
    facts.insert(
        "resource_group".into(),
        text_or_null(resource_group_of(target_ref)),
    );
    for (field, keys) in [
        ("gate_route", ["gate_route"]),
        ("mode", ["mode"]),
        ("lead_agent", ["actor"]),
        ("decided_by", ["producer_principal"]),
    ] {
        facts.insert(field.into(), text_or_null(entry_text(entry, &keys)));
    }
    facts.insert("icon".into(), json!(icon));
    facts
}

#[cfg(test)]
mod tests {
    use super::incident_facts;
    use serde_json::{json, Value};

    const AKS_REF: &str = "scope-49c6c38785e230d1/resource-group/rg-example/providers/microsoft.containerservice/managedclusters/aks-example";

    #[test]
    fn rule_incident_names_the_rule_resource_and_reason() {
        let facts = incident_facts(&json!({
            "title": "kubernetes-cluster.private-cluster - aks-example (api_server_public) (aks-example)",
            "rule_id": "kubernetes-cluster.private-cluster",
            "target_ref": AKS_REF,
            "summary": "kubernetes-cluster.private-cluster | Affected resources (1): aks-example",
            "gate_route": "hil",
            "mode": "shadow",
            "actor": "Heimdall",
            "producer_principal": "Forseti"
        }));
        assert_eq!(facts["rule_id"], "kubernetes-cluster.private-cluster");
        assert_eq!(facts["reason"], "api_server_public");
        assert_eq!(facts["statement"], Value::Null);
        assert_eq!(facts["affected_resource"], "aks-example");
        assert_eq!(facts["resource_group"], "rg-example");
        assert_eq!(facts["resource_type"], "kubernetes-cluster");
        assert_eq!(facts["icon"], "/azure-icons/kubernetes-services.svg");
        assert_eq!(facts["affected_count"], 1);
        assert_eq!(facts["affected_names"], json!(["aks-example"]));
        assert_eq!(facts["gate_route"], "hil");
        assert_eq!(facts["decided_by"], "Forseti");
    }

    #[test]
    fn recorded_sentences_and_resource_counts_are_kept() {
        let facts = incident_facts(&json!({
            "title": "postgresql-server.high-availability — PostgreSQL 서버 'psql-a'의 고가용성(HA) 모드가 비활성화되어 있습니다. (2 resources)",
            "rule_id": "postgresql-server.high-availability",
            "summary": "PostgreSQL | Affected resources (2): psql-a, psql-b",
            "target_ref": "scope-1/resource-group/rg-a/providers/microsoft.dbforpostgresql/flexibleservers/psql-a"
        }));
        assert_eq!(
            facts["statement"],
            "PostgreSQL 서버 'psql-a'의 고가용성(HA) 모드가 비활성화되어 있습니다."
        );
        assert_eq!(facts["reason"], Value::Null);
        assert_eq!(facts["affected_count"], 2);
        assert_eq!(facts["affected_names"], json!(["psql-a", "psql-b"]));
    }

    #[test]
    fn nested_and_policy_targets_resolve_without_repeating_the_policy_id() {
        let facts = incident_facts(&json!({
            "title": "Azure Policy NonCompliant: 11111111-2222-3333-4444-555555555555 (13 resources)",
            "rule_id": "azure-policy.11111111-2222-3333-4444-555555555555",
            "target_ref": "scope-1/resource-group/rg-a/providers/microsoft.network/virtualnetworks/vnet-a/subnets/workers"
        }));
        assert_eq!(facts["statement"], Value::Null);
        assert_eq!(facts["affected_resource"], "workers");
        assert_eq!(facts["resource_type"], "network.subnet");
        assert_eq!(facts["icon"], "/azure-icons/subnet.svg");
        assert_eq!(facts["affected_count"], 13);
    }

    #[test]
    fn a_bare_scope_is_a_subscription_and_not_a_resource_name() {
        for target in [
            "scope-ddcc51d93c16973d",
            "/subscriptions/11111111-2222-3333-4444-555555555555",
        ] {
            let facts = incident_facts(&json!({
                "title": format!("Microsoft Defender CSPM should be enabled ({target})"),
                "rule_id": "defender.assessment.microsoft-defender-cspm-should-be-enabled",
                "target_ref": target
            }));
            assert_eq!(facts["affected_resource"], Value::Null, "{target}");
            assert_eq!(facts["resource_type"], "subscription");
            assert_eq!(facts["icon"], "/azure-icons/subscriptions.svg");
            assert_eq!(
                facts["statement"],
                "Microsoft Defender CSPM should be enabled"
            );
            assert_eq!(facts["affected_count"], Value::Null);
        }
    }

    #[test]
    fn missing_facts_stay_empty() {
        let facts = incident_facts(&Value::Null);
        for field in [
            "title",
            "rule_id",
            "reason",
            "target_ref",
            "affected_resource",
        ] {
            assert_eq!(facts[field], Value::Null, "{field}");
        }
        assert_eq!(facts["icon"], "/azure-icons/resource-graph.svg");

        let local = incident_facts(&json!({
            "title": "Elevated container restart rate on monitored workload",
            "target_ref": "resource:compute/vm/gpu-validation"
        }));
        assert_eq!(local["rule_id"], Value::Null);
        assert_eq!(local["affected_resource"], "gpu-validation");
        assert_eq!(local["resource_type"], "compute.vm");
        assert_eq!(local["icon"], "/azure-icons/virtual-machine.svg");
    }
}
