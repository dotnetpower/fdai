// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Restarts an app in an AKS cluster, changes how many copies of it run, and returns it to an earlier
//! version. Nothing else in a cluster is read or written, and no Kubernetes secret ever is.

use super::{Azure, ProviderError, Seen, CALL_TIMEOUT, MAX_ANSWER_BYTES};
use fdai_agents::app_version;
use fdai_agents::change::Change;
use fdai_agents::workload::{self, Workload, RESTART_NOTE};
use fdai_http_runtime::aks_access::{access_of, why_closed, ACCESS_FILE, AUDIENCE, CLUSTER};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::hyper_util::client::legacy::Client;
use fdai_http_runtime::serde_json::{self, json, Value};
use fdai_http_runtime::ServiceHttpConnector;

/// The interface of one cluster, with a token of the executor's own identity.
struct Cluster {
    origin: String,
    token: String,
    client: Client<ServiceHttpConnector, Full<Bytes>>,
}

fn unknown(code: impl Into<String>) -> ProviderError {
    ProviderError::Unknown(code.into())
}

impl Cluster {
    async fn call(&self, method: Method, path: &str, body: &Value) -> Result<Value, ProviderError> {
        let payload = if body.is_null() { Vec::new() } else { body.to_string().into_bytes() };
        let request = Request::builder()
            .method(method)
            .uri(format!("{}{path}", self.origin))
            .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
            .header(header::ACCEPT, "application/json")
            // Only the named fields change. Everything else of the app stays as its team deployed it.
            .header(header::CONTENT_TYPE, "application/merge-patch+json")
            .body(Full::new(Bytes::from(payload)))
            .map_err(|_| ProviderError::Refused(String::from("request_invalid")))?;
        let exchange = async {
            let answer = self.client.request(request).await.map_err(|_| "cluster_not_reachable")?;
            let status = answer.status().as_u16();
            let body = Limited::new(answer.into_body(), MAX_ANSWER_BYTES).collect().await;
            Ok::<_, &str>((status, body.map_err(|_| "cluster_answer_incomplete")?.to_bytes()))
        };
        let (status, body) = tokio::time::timeout(CALL_TIMEOUT, exchange)
            .await
            .unwrap_or(Err("cluster_timeout"))
            .map_err(unknown)?;
        let answer = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
        let reason: String = answer["reason"].as_str().unwrap_or("").chars().take(80).collect();
        match status {
            200..=299 if answer.is_object() => Ok(answer),
            200..=299 => Err(unknown("cluster_answer_not_readable")),
            408 | 409 | 429 | 500..=599 => Err(unknown(format!("cluster_{status}:{reason}"))),
            _ => Err(ProviderError::Refused(format!("cluster_{status}:{reason}"))),
        }
    }
}

impl Cluster {
    /// The versions of the app that Kubernetes keeps.
    async fn versions(&self, app: &Workload<'_>, shown: &Value) -> Result<Vec<Value>, ProviderError> {
        let path = app_version::list_path(app.namespace, shown);
        let list = self.call(Method::GET, &path, &Value::Null).await?;
        let more = list["metadata"]["continue"].as_str().is_some_and(|next| !next.is_empty());
        let all = list["items"].as_array().filter(|_| !more).cloned();
        all.ok_or_else(|| unknown("cluster_versions_incomplete"))
    }
}

/// The app that a change is about. [`super::Azure::read`] and `write` get the Azure path of it.
fn app_at(scope: &str) -> Result<Workload<'_>, ProviderError> {
    Workload::of(scope).ok_or_else(|| ProviderError::Refused(String::from("no_app_of_a_cluster")))
}

impl Azure {
    async fn cluster(&self, path: &str) -> Result<Cluster, ProviderError> {
        let state = self.get(&format!("{path}{CLUSTER}")).await?;
        if let Some(why) = why_closed(&state) {
            return Err(ProviderError::Refused(String::from(why)));
        }
        let (file, empty) = (format!("{path}{ACCESS_FILE}"), json!({}));
        let (file, token) = tokio::join!(
            self.call(Method::POST, &file, &empty),
            self.bearer_for(AUDIENCE),
        );
        #[cfg(test)]
        if self.base != super::ARM {
            file?;
            let wait = std::time::Duration::from_secs(3);
            let client = fdai_http_runtime::build_service_http_client(wait, 1, wait);
            return Ok(Cluster { origin: self.base.clone(), token: token?, client });
        }
        let (origin, certificate) = access_of(&file?).ok_or_else(|| unknown("cluster_address_not_usable"))?;
        let client = fdai_http_runtime::build_private_https_client(Some(&certificate), false)
            .map_err(|_| unknown("cluster_certificate_not_usable"))?;
        Ok(Cluster { origin, token: token?, client })
    }

    pub(super) async fn read_app(&self, scope: &str, change: &Change) -> Result<Seen, ProviderError> {
        let app = app_at(scope)?;
        let cluster = self.cluster(app.cluster).await?;
        let shown = cluster.call(Method::GET, &app.path(), &Value::Null).await?;
        if !shown["spec"].is_object() {
            return Err(unknown("cluster_answer_without_the_app"));
        }
        if let Change::Rollout { since } = change {
            let value = workload::restart_state(&shown, *since);
            return Ok(Seen::new(value, workload::has_rolled_out(&shown)));
        }
        if let Change::AppVersion { to } = change {
            let value = app_version::state(&shown, &cluster.versions(&app, &shown).await?, to);
            let value = value.ok_or_else(|| unknown("cluster_answer_without_the_app"))?;
            return Ok(Seen::new(value, workload::is_noticed(&shown)));
        }
        let path = format!("/apis/autoscaling/v2/namespaces/{}/horizontalpodautoscalers", app.namespace);
        let scalers = cluster.call(Method::GET, &path, &Value::Null).await?;
        let more = scalers["metadata"]["continue"].as_str().is_some_and(|next| !next.is_empty());
        let scalers = scalers["items"].as_array().filter(|_| !more);
        let scalers = scalers.ok_or_else(|| unknown("cluster_autoscalers_incomplete"))?;
        // Heimdall sees whether the new copies really run.
        Ok(Seen::new(workload::copies(&shown, app.name, scalers), workload::is_noticed(&shown)))
    }

    pub(super) async fn write_app(&self, scope: &str, change: &Change, value: &Value) -> Result<(), ProviderError> {
        let app = app_at(scope)?;
        if matches!(change, Change::AppVersion { .. }) {
            let cluster = self.cluster(app.cluster).await?;
            let shown = cluster.call(Method::GET, &app.path(), &Value::Null).await?;
            let body = app_version::to_send(&shown, &cluster.versions(&app, &shown).await?, value);
            let gone = || ProviderError::Refused(String::from("the_version_is_gone"));
            return cluster.call(Method::PATCH, &app.path(), &body.ok_or_else(gone)?).await.map(|_| ());
        }
        let body = match change {
            Change::Rollout { since } => json!({"spec": {"template": {"metadata": {"annotations": {
                RESTART_NOTE: since.to_string(),
            }}}}}),
            _ => json!({"spec": {"replicas": value["replicas"]}}),
        };
        let cluster = self.cluster(app.cluster).await?;
        cluster.call(Method::PATCH, &app.path(), &body).await.map(|_| ())
    }
}

#[allow(clippy::expect_used)]
#[cfg(test)]
mod tests {
    use super::*;
    use fdai_agents::{change, permission};
    use std::time::Duration;

    /// Waits until the cluster has worked through the last change, and gives what the app shows then.
    async fn settled(azure: &Azure, app: &str, change: &Change) -> Value {
        for _ in 0..40 {
            let seen = azure.read(app, change).await.expect("read");
            if seen.settled {
                return seen.value;
            }
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        Value::Null
    }

    #[tokio::test]
    #[ignore = "needs a managed identity and FDAI_VALIDATION_AKS_APP, the Azure path of an app with two copies"]
    async fn a_real_app_restarts_once_and_gets_its_copies_back() {
        // CI runs every ignored test with a database only.
        let Ok(app) = std::env::var("FDAI_VALIDATION_AKS_APP") else { return };
        let id = "scope-0/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks/namespaces/shop/deployments/web";
        let azure = Azure::new();
        let plan = |action: &str, parameters: Value| change::plan(action, id, &parameters).expect("plan").expect("change");
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_secs();
        let (restart, more) = (plan("ops.restart-service", json!({"requested_at_s": now})), plan("ops.scale-out", json!({"replica_count": 3})));

        let namespace = app.split_once("/deployments/").expect("an app").0;
        let rights = azure.own_permissions(namespace).await.expect("rights");
        let needed = [permission::operations(&restart, id), permission::operations(&more, id)].concat();
        let roles = rights["permissions"].as_array().expect("roles");
        assert_eq!(permission::missing(roles, &needed), Vec::<String>::new(), "{rights}");

        let before = settled(&azure, &app, &restart).await;
        let goal = restart.goal(&before).expect("goal").expect("copies from before the request");
        for _ in 0..2 {
            azure.write(&app, &restart, &goal, &before).await.expect("restart");
        }
        assert_eq!(settled(&azure, &app, &restart).await, goal);

        let before = settled(&azure, &app, &more).await;
        let goal = more.goal(&before).expect("goal").expect("two copies");
        azure.write(&app, &more, &goal, &before).await.expect("scale out");
        assert_eq!(settled(&azure, &app, &more).await["replicas"], 3);
        azure.write(&app, &more, &more.restored(&before), &goal).await.expect("undo");
        assert_eq!(settled(&azure, &app, &more).await["replicas"], before["replicas"]);
    }
}
