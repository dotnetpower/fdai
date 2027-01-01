// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Takes a role on the subscription away from a managed identity, and gives it back.

use super::{principal_of, Azure, ProviderError, Seen};
use fdai_agents::role_grant::state;
use fdai_http_runtime::hyper::Method;
use fdai_http_runtime::serde_json::{json, Value};

const IDENTITY_API: &str = "2023-01-31";
const API: &str = "2022-04-01";

/// `/subscriptions/<id>` of a resource.
fn subscription(scope: &str) -> String {
    scope.split('/').take(3).collect::<Vec<_>>().join("/")
}

fn assignments_at(scope: &str) -> String {
    format!("{}/providers/Microsoft.Authorization/roleAssignments", subscription(scope))
}

impl Azure {
    pub(super) async fn read_role(&self, scope: &str, assignment: &str) -> Result<Seen, ProviderError> {
        let identity = self.get(&format!("{scope}?api-version={IDENTITY_API}")).await?;
        let missing = || ProviderError::Unknown(String::from("azure_identity_missing_in_answer"));
        let principal = identity["properties"]["principalId"].as_str().ok_or_else(missing)?;
        // At the scope and above it, so the people who own the subscription are in the list.
        let all = self.list(&format!("{}?api-version={API}&$filter=atScope()", assignments_at(scope))).await?;
        let all: Vec<Value> = all
            .into_iter()
            .map(|mut one| {
                let name = one["name"].take();
                let mut fields = one["properties"].take();
                fields["name"] = name;
                fields
            })
            .collect();
        let mut value = state(&all, assignment, principal);
        if principal_of(&self.bearer().await?).is_some_and(|own| own.eq_ignore_ascii_case(principal)) {
            value["own"] = json!(true);
        }
        Ok(Seen::new(value, true))
    }

    pub(super) async fn write_role(&self, scope: &str, assignment: &str, value: &Value) -> Result<(), ProviderError> {
        let path = format!("{}/{assignment}?api-version={API}", assignments_at(scope));
        let (method, body) = if value["role"].is_null() {
            (Method::DELETE, Value::Null)
        } else {
            (Method::PUT, json!({"properties": value["_assignment"]}))
        };
        self.call(method, &path, &body).await.map(|_| ())
    }
}
