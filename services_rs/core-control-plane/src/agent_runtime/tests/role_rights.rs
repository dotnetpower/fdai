// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A proposal to take a role away names the only role that is too wide, and leaves a choice to a person.

use super::*;
use fdai_agents::role_grant::{ACTION, OWNER, PRIVILEGED};

const IDENTITY: &str = "scope-1/resource-group/rg/providers/microsoft.managedidentity/userassignedidentities/app-id";
const PRINCIPAL: &str = "00000000-0000-0000-0000-0000000000aa";

impl Lab {
    async fn role(&self, name: &str, principal: &str, kind: &str, role: &str) {
        let role = json!({"type": "authorization.role-assignment", "name": name, "properties": {"properties": {
            "principalId": principal, "principalType": kind, "scope": "/subscriptions/sub-1",
            "roleDefinitionId": format!("/providers/Microsoft.Authorization/RoleDefinitions/{role}"),
        }}});
        self.db.query(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES \
            ('scope-1/providers/microsoft.authorization/roleassignments/{name}', 'Resource', '{role}')")).await;
    }

    async fn wide_identity(&self, finding: &str) {
        let id = format!("00000000-0000-0000-0000-0000000000{finding}");
        self.db.query(&format!(
            "INSERT INTO ontology_finding (id, rule_id, resource_ref, severity, state, detected_at) \
             VALUES ('{id}', 'identity.{finding}', '{IDENTITY}', 'high', 'open', now())")).await;
        let change = json!({
            "change": "opened", "finding_id": id, "rule_id": format!("identity.{finding}"), "action_type": ACTION,
            "category": "security", "severity": "high", "resource_ref": IDENTITY, "resource_name": "app-id",
            "resource_type": "managed-identity", "reason": "too_wide", "parameters": null,
        });
        let mut client = PgWireClient::connect(&self.db.cfg).await.expect("connect");
        remember_findings(&mut client, &[change]).await.expect("remember");
        client.terminate().await.expect("close");
        self.settle().await;
    }

    async fn role_proposals(&self) -> Vec<Vec<String>> {
        self.db.query(&format!(
            "SELECT value->>'rule_id', value->>'state', COALESCE(value->'parameters'->>'assignment', '') \
             FROM agent_state WHERE agent = 'Thor' AND key LIKE 'run:%' \
               AND value->>'action_type' = '{ACTION}' ORDER BY 1")).await
    }
}

agent_tests! {
    a_proposal_to_take_a_role_away_names_the_only_wide_one(lab) {
        lab.resource(IDENTITY).await;
        lab.db.query(&format!("UPDATE ontology_resource SET properties = \
            '{{\"type\": \"managed-identity\", \"properties\": {{\"properties\": {{\"principalId\": \"{PRINCIPAL}\"}}}}}}' \
            WHERE id = '{IDENTITY}'")).await;
        let first = "00000000-0000-0000-0000-000000000001";
        lab.role(first, PRINCIPAL, "ServicePrincipal", PRIVILEGED[1]).await;
        lab.role("00000000-0000-0000-0000-000000000002", "anna", "User", OWNER).await;
        lab.wide_identity("ab").await;
        let known = lab.role_proposals().await;
        assert_eq!(known.len(), 1, "{known:?}");
        assert_eq!(known[0][1..3], ["awaiting_approval", first], "{known:?}");
        // With a second wide role nobody can tell which one has to go.
        lab.role("00000000-0000-0000-0000-000000000003", PRINCIPAL, "ServicePrincipal", OWNER).await;
        lab.db.query("DELETE FROM agent_state WHERE agent = 'Thor' AND key LIKE 'run:%'").await;
        lab.wide_identity("ac").await;
        assert!(lab.role_proposals().await.iter().all(|run| run[2].is_empty()), "{:?}", lab.role_proposals().await);
    }
}
