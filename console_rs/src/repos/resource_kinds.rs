// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! What a screen counts and draws as a resource. Every list, count and diagram asks here.
//!
//! The inventory also holds two things that the Azure portal does not list as resources:
//!
//! - **Access rights.** A role assignment says who may do what on a scope. It is shown as a right of
//!   that scope and of its principal, with the name of the principal (`governance::fetch_rights`).
//! - **Parts of a resource**, such as a private DNS link or a subnet. They stay folded and can be
//!   shown on request. A part with a problem is always shown and counted.
//!
//! Only the presentation is decided here. Collection, detection, the record of changes and the
//! permission checks of the reports keep reading every row.

macro_rules! type_sql {
    () => {
        "LOWER(COALESCE(properties->>'type', ''))"
    };
}
macro_rules! azure_type_sql {
    () => {
        "LOWER(COALESCE(properties->'properties'->>'providerType', properties->>'provider_type', \
         properties->>'type', ''))"
    };
}

/// Condition for a row that is an access right.
macro_rules! right_sql {
    () => {
        concat!(
            "(", $crate::repos::resource_kinds::type_sql!(), " LIKE 'authorization.%' OR ",
            $crate::repos::resource_kinds::azure_type_sql!(), " ~ '^microsoft[.]authorization/(role|deny)')"
        )
    };
}

/// Condition for a row that is a part of another resource: a type that belongs to another one, or a
/// nested Azure type, except the nested ones that people run and pay for by themselves.
macro_rules! part_sql {
    () => {
        concat!(
            "(", $crate::repos::resource_kinds::type_sql!(), " IN ('network.subnet', 'network.private-dns-zone-link', \
             'compute.vm-extension', 'compute.vm-run-command', 'compute.vm-shutdown-schedule', \
             'compute.restore-point-collection', 'kubernetes-node-pool', 'managed-certificate') \
             OR (", $crate::repos::resource_kinds::azure_type_sql!(), " LIKE '%/%/%' AND ",
            $crate::repos::resource_kinds::azure_type_sql!(), " !~ '^microsoft[.](resources/subscriptions/resourcegroups\
|sql/[^/]+/(databases|elasticpools)|netapp/netappaccounts/.+|web/sites/slots|compute/galleries/.+\
|cognitiveservices/accounts/projects|synapse/workspaces/(sqlpools|bigdatapools)|kusto/clusters/databases\
|machinelearningservices/workspaces/(onlineendpoints|batchendpoints)|communication/emailservices/domains)$'))"
        )
    };
}

/// Condition for what every screen counts as a resource: no access right, and a part only when it
/// has a problem.
macro_rules! counted_resource_sql {
    () => {
        concat!(
            "(object_type = 'Resource' AND NOT ", $crate::repos::resource_kinds::right_sql!(),
            " AND (NOT ", $crate::repos::resource_kinds::part_sql!(), " OR ",
            $crate::repos::overview::effective_state_sql!(), " IN ",
            $crate::repos::overview::problem_states_sql!(), "))"
        )
    };
}
pub(crate) use {azure_type_sql, counted_resource_sql, part_sql, right_sql, type_sql};

pub(crate) const RIGHT_SQL: &str = right_sql!();
pub(crate) const PART_SQL: &str = part_sql!();
/// Condition for a resource or a part of one: every row that is no access right.
pub(crate) const WITH_PARTS_SQL: &str = concat!("(object_type = 'Resource' AND NOT ", right_sql!(), ")");
pub(crate) const COUNTED_SQL: &str = counted_resource_sql!();

/// Rust side of [`RIGHT_SQL`] and [`PART_SQL`] for a type that was already read.
pub(crate) fn is_right_type(kind: &str) -> bool {
    let kind = kind.trim().to_ascii_lowercase();
    kind.starts_with("authorization.")
        || kind.strip_prefix("microsoft.authorization/").is_some_and(|k| k.starts_with("role") || k.starts_with("deny"))
}

/// See [`is_right_type`]. A nested Azure type that has no name here is a part as well.
pub(crate) fn is_part_type(kind: &str) -> bool {
    let kind = kind.trim().to_ascii_lowercase();
    matches!(
        kind.as_str(),
        "network.subnet" | "network.private-dns-zone-link" | "compute.vm-extension" | "compute.vm-run-command"
            | "compute.vm-shutdown-schedule" | "compute.restore-point-collection" | "kubernetes-node-pool"
            | "managed-certificate"
    ) || kind.starts_with("microsoft.") && kind.split('/').count() > 2 && !is_right_type(&kind)
}

/// `condition` for a query that calls the table `alias`.
pub(crate) fn of(alias: &str, condition: &str) -> String {
    condition
        .replace("properties->", &format!("{alias}.properties->"))
        .replace("(object_type", &format!("({alias}.object_type"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::cell_str;
    use crate::repos::test_graph::TestGraph;

    #[test]
    fn an_alias_reaches_every_column_and_no_key() {
        let sql = of("r", COUNTED_SQL);
        assert!(sql.starts_with("(r.object_type = 'Resource'"));
        assert!(sql.contains("r.properties->'properties'->>'providerType'"));
        assert!(!sql.contains("(properties->") && !sql.contains(" properties->"), "{sql}");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    #[allow(clippy::expect_used)]
    async fn a_right_is_never_a_resource_and_a_part_counts_only_with_a_problem() {
        // id, canonical type, Azure type, state, what it is
        let rows = [
            ("role", "authorization.role-assignment", "microsoft.authorization/roleassignments", "", "right"),
            ("role-raw", "microsoft.authorization/denyAssignments", "Microsoft.Authorization/denyAssignments", "", "right"),
            ("lock", "microsoft.authorization/locks", "microsoft.authorization/locks", "", "resource"),
            ("vm", "compute.vm", "microsoft.compute/virtualmachines", "Succeeded", "resource"),
            ("group", "resource-group", "Microsoft.Resources/subscriptions/resourceGroups", "", "resource"),
            ("db", "sql-database", "Microsoft.Sql/servers/databases", "", "resource"),
            ("no-azure-type", "compute.vm", "", "", "resource"),
            ("subnet", "network.subnet", "Microsoft.Network/virtualNetworks/subnets", "Succeeded", "part"),
            ("link", "network.private-dns-zone-link", "", "", "part"),
            ("schedule", "compute.vm-shutdown-schedule", "microsoft.devtestlab/schedules", "", "part"),
            ("new-nested", "microsoft.new/things/bits", "microsoft.new/things/bits", "", "part"),
            ("bad-link", "network.private-dns-zone-link", "microsoft.network/privatednszones/virtualnetworklinks", "Failed", "part, counted"),
        ];
        let graph = TestGraph::create("resource_kinds", &[], &[]).await;
        for (id, kind, azure, state, _) in rows {
            let properties = serde_json::json!({ "type": kind, "properties": {
                "providerType": if azure.is_empty() { serde_json::Value::Null } else { serde_json::json!(azure) },
                "properties": { "provisioningState": state } } });
            graph.run(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('{id}', 'Resource', '{properties}')")).await;
        }
        graph.run("INSERT INTO ontology_resource (id, object_type, properties) VALUES ('rule', 'Rule', '{}')").await;
        let sql = format!(
            "SELECT r.id, CASE WHEN {} THEN 'right' WHEN {} THEN 'part' ELSE 'resource' END \
               || CASE WHEN {} AND {} THEN ', counted' ELSE '' END, ({})::text FROM ontology_resource r",
            of("r", RIGHT_SQL), of("r", PART_SQL), of("r", PART_SQL), of("r", COUNTED_SQL), of("r", WITH_PARTS_SQL)
        );
        let read = graph.db.query_single_readonly(&sql).await.expect("the conditions are valid SQL");
        let counted = graph.db.query_single_readonly(&format!("SELECT count(*) FROM ontology_resource WHERE {}", COUNTED_SQL)).await.expect("a count");
        graph.remove().await;
        for (id, _, _, _, what) in rows {
            let row = read.rows.iter().find(|r| cell_str(r, 0) == id).expect("the row");
            assert_eq!(cell_str(row, 1), what, "{id}");
            assert_eq!(cell_str(row, 2) == "true", what != "right", "{id}");
        }
        assert_eq!(cell_str(&counted.rows[0], 0), "6", "five resources and the part that failed");
    }
}
