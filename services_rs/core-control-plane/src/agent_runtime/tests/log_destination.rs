// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! A proposal to turn on logs names the workspace of this installation, as soon as there is one.

use super::*;
use fdai_agents::diagnostics::ENABLE;

pub(super) const CUSTOMER: &str = "00000000-0000-0000-0000-00000000000b";
const VAULT: &str = "scope-1/resource-group/rg/providers/microsoft.keyvault/vaults/vault-1";
const WORKSPACE: &str = "scope-2/resource-group/rg/providers/microsoft.operationalinsights/workspaces/central";

impl Lab {
    async fn silent_vault(&self) {
        let mut client = PgWireClient::connect(&self.db.cfg).await.expect("connect");
        let id = "00000000-0000-0000-0000-0000000000aa";
        self.db
            .query(&format!(
                "INSERT INTO ontology_finding (id, rule_id, resource_ref, severity, state, detected_at) \
                 VALUES ('{id}', 'vault.logs', '{VAULT}', 'high', 'open', now())"
            ))
            .await;
        let change = json!({
            "change": "opened", "finding_id": id, "rule_id": "vault.logs", "action_type": ENABLE,
            "category": "security", "severity": "high", "resource_ref": VAULT, "resource_name": "vault-1",
            "resource_type": "secret-store", "reason": "no_logs", "parameters": null,
        });
        remember_findings(&mut client, &[change]).await.expect("remember");
        client.terminate().await.expect("close");
        self.settle().await;
    }

    async fn proposals(&self) -> Vec<Vec<String>> {
        self.db
            .query(&format!(
                "SELECT value->>'state', COALESCE(value->'parameters'->>'workspace', '') FROM agent_state \
                 WHERE agent = 'Thor' AND key LIKE 'run:%' AND value->>'action_type' = '{ENABLE}' ORDER BY 1 DESC"
            ))
            .await
    }
}

agent_tests! {
    a_proposal_to_turn_on_logs_follows_the_workspace_of_the_installation(lab) {
        lab.resource(VAULT).await;
        lab.silent_vault().await;
        // Nobody has collected the workspace yet, so the work stays with a person.
        assert_eq!(lab.proposals().await, [["recommended", ""]]);
        lab.db.query(&format!("INSERT INTO ontology_resource (id, object_type, properties) VALUES \
            ('{WORKSPACE}', 'Resource', '{{\"properties\": {{\"providerType\": \"Microsoft.OperationalInsights/workspaces\", \
              \"properties\": {{\"customerId\": \"{}\"}}}}}}')", CUSTOMER.to_uppercase())).await;
        lab.db.query("DELETE FROM agent_state WHERE key = 'log-destination'").await;
        lab.settle().await;
        assert_eq!(lab.proposals().await, [["superseded", ""], ["awaiting_approval", WORKSPACE]]);
        // The same workspace asks nobody again, also when the inventory misses it for a while.
        lab.db.query(&format!("DELETE FROM ontology_resource WHERE id = '{WORKSPACE}'")).await;
        lab.db.query("UPDATE agent_state SET value = value || '{\"at_s\": 0}' WHERE key = 'log-destination'").await;
        lab.settle().await;
        assert_eq!(lab.proposals().await.len(), 2);
    }
}
