// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! The roles that a managed identity holds on its subscription.
//!
//! Azure keeps each role as a resource of its own, so they are read beside the row of the identity. A
//! rule cannot name the role to take away. Forseti adds it when only one is too wide. With more of them
//! a person has to choose.

use super::super::store::{cell, AgentTx};
use super::text;
use fdai_agents::change::{azure_type, ROLES_OF_THE_SUBSCRIPTION};
use fdai_agents::role_grant::{too_wide, ACTION, ASSIGNMENT, IDENTITY, OWNER};
use fdai_http_runtime::pg_adapter::pg_quote_literal;
use fdai_http_runtime::serde_json::{self, json, Value};

/// Adds the roles of an identity, and the owners of its subscription, to its inventory row. Without any
/// known role the row stays as it is, because then nobody has read them.
pub(super) async fn add_to_row(tx: &mut AgentTx<'_>, resource: &str, row: &mut Value) -> Result<(), String> {
    let Some(principal) = row["properties"]["principalId"].as_str().filter(|_| azure_type(resource) == IDENTITY) else {
        return Ok(());
    };
    let scope = resource.split('/').next().unwrap_or("");
    let rows = tx
        .sql(&format!(
            "SELECT ((properties #> '{{properties,properties}}') || jsonb_build_object('name', properties->>'name'))::text \
             FROM ontology_resource WHERE object_type = 'Resource' \
               AND properties @> '{{\"type\":\"authorization.role-assignment\"}}' AND starts_with(id, {}) \
               AND (lower(properties #>> '{{properties,properties,principalId}}') = {} \
                 OR lower(properties #>> '{{properties,properties,roleDefinitionId}}') LIKE '%/{OWNER}') \
             ORDER BY id LIMIT 500",
            pg_quote_literal(&format!("{scope}/")),
            pg_quote_literal(&principal.to_ascii_lowercase()),
        ))
        .await?;
    let roles: Vec<Value> = rows.iter().filter_map(|row| serde_json::from_str(cell(row, 0)).ok()).collect();
    if !roles.is_empty() {
        row[ROLES_OF_THE_SUBSCRIPTION] = Value::Array(roles);
    }
    Ok(())
}

/// Names the role in a proposal that takes one away and names none.
pub(super) async fn add(tx: &mut AgentTx<'_>, problem: &mut Value) -> Result<(), String> {
    if text(problem, "action_type") != ACTION || problem["parameters"][ASSIGNMENT].is_string() {
        return Ok(());
    }
    let resource = text(problem, "resource_ref").to_string();
    let Some((row, _)) = super::cost::inventory_row(tx, &resource).await? else {
        return Ok(());
    };
    let (roles, principal) = (row[ROLES_OF_THE_SUBSCRIPTION].as_array(), row["properties"]["principalId"].as_str());
    let (Some(roles), Some(principal)) = (roles, principal) else {
        return Ok(());
    };
    if let [only] = too_wide(roles, principal).as_slice() {
        if !problem["parameters"].is_object() {
            problem["parameters"] = json!({});
        }
        problem["parameters"][ASSIGNMENT] = json!(only);
    }
    Ok(())
}
