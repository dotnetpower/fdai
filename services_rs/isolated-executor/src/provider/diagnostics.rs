// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads and writes the setting that sends the logs of a resource to a workspace.

use super::{Azure, ProviderError, Seen};
use fdai_agents::change::azure_type;
use fdai_agents::diagnostics::{routed, setting, state, SETTING};
use fdai_contracts::arm_scope::arm_scope;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{json, Value};

const API: &str = "2021-05-01-preview";
const SQL_API: &str = "2021-11-01";
const SUBSCRIPTIONS: &str = "/subscriptions?api-version=2022-12-01";

fn settings_at(scope: &str, part: &str) -> String {
    format!("{scope}{part}/providers/Microsoft.Insights/diagnosticSettings")
}

fn audit_at(owner: &str) -> String {
    format!("{owner}/auditingSettings/default?api-version={SQL_API}")
}

impl Azure {
    pub(super) async fn read_diagnostics(&self, scope: &str, part: &str, audited: bool) -> Result<Seen, ProviderError> {
        let settings = self.list(&format!("{}?api-version={API}", settings_at(scope, part))).await?;
        let audit = if audited { Some(self.is_audited(scope).await?) } else { None };
        let names = routed(&settings);
        Ok(Seen::new(state(names.iter().map(String::as_str), audit), true))
    }

    /// The audit of a server covers each of its databases.
    async fn is_audited(&self, database: &str) -> Result<bool, ProviderError> {
        let server = database.rsplit_once("/databases/").map_or(database, |(server, _)| server);
        for owner in [database, server] {
            let answer = self.get(&audit_at(owner)).await?;
            match answer["properties"]["state"].as_str() {
                Some(state) if state.eq_ignore_ascii_case("enabled") => return Ok(true),
                Some(_) => {}
                None => return Err(ProviderError::Unknown(String::from("azure_audit_missing_in_answer"))),
            }
        }
        Ok(false)
    }

    pub(super) async fn write_diagnostics(
        &self,
        scope: &str,
        part: &str,
        workspace: &str,
        value: &Value,
        now: &Value,
    ) -> Result<(), ProviderError> {
        let path = format!("{}/{SETTING}?api-version={API}", settings_at(scope, part));
        let audit = |on: bool| {
            let state = if on { "Enabled" } else { "Disabled" };
            json!({"properties": {"state": state, "isAzureMonitorTargetEnabled": on}})
        };
        // An audit without a place to go would only look complete, so the setting comes first and goes last.
        if value["fdai"] == true {
            let workspace = self.workspace_at(scope, workspace).await?;
            let kind = azure_type(scope);
            self.call(Method::PUT, &path, &setting(&kind, &workspace, value["audit"] == true)).await?;
        }
        if value["audit"].is_boolean() && value["audit"] != now["audit"] {
            self.call(Method::PUT, &audit_at(scope), &audit(value["audit"] == true)).await?;
        }
        if value["fdai"] == false && now["fdai"] == true {
            self.call(Method::DELETE, &path, &Value::Null).await?;
        }
        Ok(())
    }

    /// The Azure path of the workspace. It is often in a central subscription of its own, and the hash in
    /// the neutral id fits only the right one.
    async fn workspace_at(&self, scope: &str, workspace: &str) -> Result<String, ProviderError> {
        let own = scope.split('/').nth(2).unwrap_or("");
        if let Some(path) = arm_scope(workspace, own) {
            return Ok(path);
        }
        let known = self.list(SUBSCRIPTIONS).await?;
        let mut ids = known.iter().filter_map(|one| one["subscriptionId"].as_str());
        ids.find_map(|id| arm_scope(workspace, id))
            .ok_or_else(|| ProviderError::Refused(String::from("the_workspace_is_in_an_unreachable_subscription")))
    }
}
