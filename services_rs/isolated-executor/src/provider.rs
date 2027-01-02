// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Changes Azure resources for approved runs.
//!
//! Every action here is reversible: the value before the change is read first, and a rollback
//! restores it only while the resource still holds the value that this executor wrote.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use fdai_agents::change::{
    find_tag, network_access, replicas, restarted, zones, Change, Write, DRILL_ALLOWED, DRILL_TAG, TASK_FAILED,
    TASK_SUCCEEDED,
};
use fdai_agents::permission::usual_role;
use fdai_agents::redundancy::Copies;
use fdai_agents::{app_size, network_rule, open_port, waf_gateway, waf_rules};
use fdai_contracts::arm_scope::arm_scope;
use fdai_agents::python_task::machine_is_ready;
use fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs;
use fdai_http_runtime::{model_provisioning::AzureAuthMode, KeylessAzureAdapter};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

mod cluster;
mod diagnostics;
mod disk;
mod role;
mod revision;

const ARM: &str = "https://management.azure.com";
const TAGS: &str = "/providers/Microsoft.Resources/tags/default?api-version=2021-04-01";
const VM_API: &str = "2024-07-01";
const POSTGRES_API: &str = "2024-08-01";
const SQL_API: &str = "2023-08-01";
const NETWORK_API: &str = "2024-05-01";
const APP_API: &str = "2024-03-01";
const STACK_API: &str = "2024-03-01";
const WEB_API: &str = "2023-12-01";
const CALL_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_REPORT_CHARS: usize = 2000;
const MAX_REASON_CHARS: usize = 300;
const MAX_OPERATION_CHARS: usize = 4096;
const MAX_LIST_PAGES: usize = 5;
/// Clients mount an NFS share without HTTPS, so they would lose it.
const NFS_NEEDS_HTTP: &str = "an_nfs_share_needs_this_setting";
const GIVE_ROLES: &str = "Microsoft.Authorization/roleAssignments/write";
const MAX_ANSWER_BYTES: usize = 1024 * 1024;
/// Without a managed identity, wait before asking for a token again.
const TOKEN_RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProviderError {
    /// Azure answered that it did not accept the request, so nothing changed.
    Refused(String),
    /// Nobody can say yet whether the request had an effect. The caller tries again.
    Unknown(String),
}

impl ProviderError {
    /// Azure was busy and did not take the request, so a repeat cannot do the work twice.
    pub(crate) fn turned_away(&self) -> bool {
        matches!(self, Self::Unknown(why) if ["azure_409", "azure_412", "azure_429"].iter().any(|code| why.starts_with(code)))
    }
}

/// What a resource shows now.
#[derive(Debug)]
pub(crate) struct Seen {
    pub(crate) value: Value,
    /// False while Azure still works on an earlier request.
    pub(crate) settled: bool,
    /// What a finished task left behind.
    pub(crate) report: Value,
}

/// What became of a request that Azure accepted and then worked on by itself.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Work {
    Running,
    Ended,
    /// Azure gave up, for this reason.
    Failed(String),
}

impl Seen {
    fn new(value: Value, settled: bool) -> Self {
        Self { value, settled, report: Value::Null }
    }
}

/// The right that Azure names in its refusal, with the built-in role that usually has it.
fn missing_right(message: &str) -> Option<String> {
    // For a linked resource, Azure first names the right that is there.
    let after = message.split_once("action(s) '").or_else(|| message.split_once("action '"))?.1;
    let right = after.split(['\'', ',']).next().unwrap_or("");
    let plain = (1..=160).contains(&right.len())
        && right.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '/' | '-' | '_'));
    plain.then(|| format!("{right}:{}", usual_role(right)))
}

/// The end of a text, cut at a character.
fn tail(text: &str) -> String {
    text.chars().skip(text.chars().count().saturating_sub(MAX_REPORT_CHARS)).collect()
}

fn task_path(scope: &str, run: &str) -> String {
    format!("{scope}/runCommands/fdai-{run}?api-version={VM_API}")
}

/// The deployment stack that holds a gateway, in the resource group of its virtual network.
fn stack_path(network: &str) -> String {
    let group = network.split("/providers/").next().unwrap_or("");
    format!("{group}/providers/Microsoft.Resources/deploymentStacks/{}", waf_gateway::stack_name(network))
}

/// Sets one value inside a document and creates the objects on the way to it.
fn put_at(document: &mut Value, pointer: &str, value: &Value) {
    let mut slot = document;
    for name in pointer.split('/').skip(1) {
        slot = &mut slot[name];
    }
    *slot = value.clone();
}

const fn redundancy_api(copies: Copies) -> &'static str {
    match copies {
        Copies::Standby => POSTGRES_API,
        Copies::Zones | Copies::Backups => SQL_API,
    }
}

/// The object id of the identity that a token stands for.
fn principal_of(token: &str) -> Option<String> {
    let claims = URL_SAFE_NO_PAD.decode(token.split('.').nth(1)?.trim_end_matches('=')).ok()?;
    let claims: Value = serde_json::from_slice(&claims).ok()?;
    claims["oid"].as_str().map(str::to_ascii_lowercase)
}

enum Token {
    ManagedIdentity(Option<KeylessAzureAdapter>),
    #[cfg(test)]
    Fixed,
}

pub(crate) struct Azure {
    base: String,
    token: Token,
    token_failed_at: Mutex<Option<Instant>>,
}

impl Azure {
    pub(crate) fn new() -> Self {
        Self {
            base: String::from(ARM),
            token: Token::ManagedIdentity(KeylessAzureAdapter::try_new(None).ok()),
            token_failed_at: Mutex::new(None),
        }
    }

    #[cfg(test)]
    pub(crate) fn at(base: String) -> Self {
        Self { base, token: Token::Fixed, token_failed_at: Mutex::new(None) }
    }

    /// Only the executor's own managed identity may change a resource. The signed-in user of a
    /// developer machine never does.
    async fn bearer(&self) -> Result<String, ProviderError> {
        self.bearer_for(&format!("{ARM}/")).await
    }

    async fn bearer_for(&self, audience: &str) -> Result<String, ProviderError> {
        let unavailable = || ProviderError::Unknown(String::from("executor_identity_unavailable"));
        let adapter = match &self.token {
            Token::ManagedIdentity(adapter) => adapter.as_ref().ok_or_else(unavailable)?,
            #[cfg(test)]
            Token::Fixed => return Ok(String::from("test-token")),
        };
        let failed = |value: Option<Instant>| {
            *self.token_failed_at.lock().unwrap_or_else(|e| e.into_inner()) = value;
        };
        let last = *self.token_failed_at.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < TOKEN_RETRY) {
            return Err(unavailable());
        }
        let mode = AzureAuthMode::FdaiExecutionIdentity;
        let asked = adapter.acquire_bearer_token_for_mode(audience, mode, None, None);
        match tokio::time::timeout(CALL_TIMEOUT, asked).await {
            Ok(Ok((token, _))) => {
                failed(None);
                Ok(token)
            }
            _ => {
                failed(Some(Instant::now()));
                Err(unavailable())
            }
        }
    }

    async fn call(&self, method: Method, path: &str, body: &Value) -> Result<Value, ProviderError> {
        self.call_when(method, path, body, None).await.map(|(answer, _)| answer)
    }

    /// With an entity tag, Azure refuses the request when somebody changed the resource since.
    /// The second part of the answer is the path that tells how the accepted work goes on.
    async fn call_when(
        &self,
        method: Method,
        path: &str,
        body: &Value,
        unchanged: Option<&str>,
    ) -> Result<(Value, Option<String>), ProviderError> {
        let token = self.bearer().await?;
        let uri = format!("{}{path}", self.base);
        let payload = if body.is_null() { Vec::new() } else { body.to_string().into_bytes() };
        let mut request = Request::builder();
        if let Some(tag) = unchanged {
            request = request.header(header::IF_MATCH, tag);
        }
        let request = request
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
            // Azure refuses a POST without a length, and the client adds none to an empty body.
            .header(header::CONTENT_LENGTH, payload.len())
            .body(Full::new(Bytes::from(payload)))
            .map_err(|_| ProviderError::Refused(String::from("request_invalid")))?;
        let client = fdai_http_runtime::build_service_http_client::<Full<Bytes>>(
            Duration::from_secs(3),
            1,
            Duration::from_secs(5),
        );
        let exchange = async {
            let answer = client.request(request).await.map_err(|_| "azure_not_reachable")?;
            let status = answer.status().as_u16();
            // The token goes to this address again, so it must be the same service.
            let work = answer
                .headers()
                .get("azure-asyncoperation")
                .and_then(|address| address.to_str().ok())
                .and_then(|address| address.strip_prefix(self.base.as_str()))
                .filter(|path| path.starts_with("/subscriptions/") && path.len() <= MAX_OPERATION_CHARS)
                .map(String::from);
            let body = Limited::new(answer.into_body(), MAX_ANSWER_BYTES)
                .collect()
                .await
                .map_err(|_| "azure_answer_incomplete")?
                .to_bytes();
            let body = serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null);
            Ok::<_, &str>((status, body, work))
        };
        let (status, answer, work) = tokio::time::timeout(CALL_TIMEOUT, exchange)
            .await
            .unwrap_or(Err("azure_timeout"))
            .map_err(|reason| ProviderError::Unknown(String::from(reason)))?;
        let code: String = answer["error"]["code"].as_str().unwrap_or("").chars().take(80).collect();
        match status {
            200..=299 => Ok((answer, work)),
            // After 412, the caller reads the newer state and decides again.
            408 | 409 | 412 | 429 | 500..=599 => Err(ProviderError::Unknown(format!("azure_{status}:{code}"))),
            // A vault refuses a new way to check its callers with this code, and its text is for the portal.
            400 if code == "InsufficientPermissions" && path.to_ascii_lowercase().contains("/microsoft.keyvault/vaults/") => {
                Err(ProviderError::Refused(format!("azure_403:{code}:{GIVE_ROLES}:{}", usual_role(GIVE_ROLES))))
            }
            _ => {
                let missing = missing_right(answer["error"]["message"].as_str().unwrap_or(""))
                    .filter(|_| status == 403).map(|right| format!(":{right}")).unwrap_or_default();
                Err(ProviderError::Refused(format!("azure_{status}:{code}{missing}")))
            }
        }
    }

    /// Why this change must not happen although Azure would accept it.
    pub(crate) async fn harm(&self, scope: &str, change: &Change) -> Result<Option<&'static str>, ProviderError> {
        let Change::Setting { api, pointer: "/properties/supportsHttpsTrafficOnly", .. } = change else {
            return Ok(None);
        };
        let account = self.get(&format!("{scope}?api-version={api}")).await?;
        if account["properties"]["isNfsV3Enabled"] == true {
            return Ok(Some(NFS_NEEDS_HTTP));
        }
        // Only this kind of account has NFS shares.
        if account["kind"] != "FileStorage" {
            return Ok(None);
        }
        let shares = self.list(&format!("{scope}/fileServices/default/shares?api-version={api}")).await?;
        let nfs = shares.iter().any(|share| share["properties"]["enabledProtocols"].as_str().is_some_and(|name| name.eq_ignore_ascii_case("nfs")));
        Ok(nfs.then_some(NFS_NEEDS_HTTP))
    }

    async fn get(&self, path: &str) -> Result<Value, ProviderError> {
        self.call(Method::GET, path, &Value::Null).await
    }

    /// The roles and the deny assignments that hold for this service at one place.
    pub(crate) async fn own_permissions(&self, scope: &str) -> Result<Value, ProviderError> {
        let token = self.bearer().await?;
        let at = |list: &str| format!("{scope}/providers/Microsoft.Authorization/{list}?api-version=2022-04-01");
        let roles = self.get(&at("permissions")).await?;
        let denies = self.get(&format!("{}&$filter=atScope()", at("denyAssignments"))).await.ok();
        // More pages than one would leave something out, and nobody may take that for "not allowed".
        let whole = |answer: &Value| answer["value"].is_array() && answer["nextLink"].as_str().is_none_or(str::is_empty);
        if !whole(&roles) {
            return Err(ProviderError::Unknown(String::from("permissions_incomplete")));
        }
        Ok(json!({
            "principal_id": principal_of(&token),
            "permissions": roles["value"],
            "deny_assignments": denies.filter(whole).map(|answer| answer["value"].clone()),
        }))
    }

    /// How far Azure is with a request that it accepted earlier.
    pub(crate) async fn work(&self, path: &str) -> Result<Work, ProviderError> {
        let answer = self.get(path).await?;
        Ok(match answer["status"].as_str().unwrap_or("") {
            "Succeeded" | "" => Work::Ended,
            "Failed" | "Canceled" => {
                let part = |name: &str| answer["error"][name].as_str().unwrap_or("");
                let reason = format!("azure_work_failed:{}: {}", part("code"), part("message"));
                Work::Failed(reason.chars().take(MAX_REASON_CHARS).collect())
            }
            _ => Work::Running,
        })
    }

    async fn tag(&self, scope: &str, name: &str) -> Result<Value, ProviderError> {
        let answer = self.get(&format!("{scope}{TAGS}")).await?;
        // For a resource group without any tag, Azure leaves out the whole field.
        let tags = &answer["properties"]["tags"];
        if !answer["properties"].is_object() || !(tags.is_object() || tags.is_null()) {
            return Err(ProviderError::Unknown(String::from("azure_tags_missing_in_answer")));
        }
        Ok(find_tag(tags, name))
    }

    /// Whether the owner of the resource allows drills on it.
    pub(crate) async fn allows_drills(&self, scope: &str) -> Result<bool, ProviderError> {
        Ok(self.tag(scope, DRILL_TAG).await? == DRILL_ALLOWED)
    }

    pub(crate) async fn read(&self, scope: &str, change: &Change) -> Result<Seen, ProviderError> {
        let settled = |answer: &Value| {
            answer.pointer("/properties/provisioningState").and_then(Value::as_str).is_none_or(
                |state| matches!(state, "Succeeded" | "Failed" | "Canceled"),
            )
        };
        Ok(match change {
            Change::Tag { name, .. } => {
                Seen::new(self.tag(scope, name).await?, true)
            }
            Change::Setting { part, api, pointer, absent, .. } => {
                let answer = self.get(&format!("{scope}{part}?api-version={api}")).await?;
                let known = answer.pointer(pointer).filter(|value| !value.is_null());
                Seen::new(known.unwrap_or(absent).clone(), settled(&answer))
            }
            Change::PublicNetwork { api, pointer } => {
                let answer = self.get(&format!("{scope}?api-version={api}")).await?;
                Seen::new(network_access(&answer, pointer), settled(&answer))
            }
            Change::OpenPort { port } => {
                let answer = self.get(&format!("{scope}?api-version={NETWORK_API}")).await?;
                let rules = open_port::rules(&answer["properties"]["securityRules"], *port);
                let missing = || ProviderError::Unknown(String::from("azure_rules_missing_in_answer"));
                Seen::new(rules.ok_or_else(missing)?, settled(&answer))
            }
            Change::WafRules { against, .. } => {
                let answer = self.get(&format!("{scope}?api-version={NETWORK_API}")).await?;
                let missing = || ProviderError::Unknown(String::from("azure_policy_missing_in_answer"));
                Seen::new(waf_rules::state(&answer["properties"], against).ok_or_else(missing)?, settled(&answer))
            }
            Change::WafGateway { servers, .. } => self.read_gateway(scope, servers).await?,
            Change::Diagnostics { part, audited, .. } => self.read_diagnostics(scope, part, *audited).await?,
            Change::AppSize => {
                let answer = self.get(&format!("{scope}?api-version={APP_API}")).await?;
                let missing = || ProviderError::Unknown(String::from("azure_containers_missing_in_answer"));
                Seen::new(app_size::state(&answer["properties"]).ok_or_else(missing)?, settled(&answer))
            }
            Change::Redundancy(copies) => {
                let answer = self.get(&format!("{scope}?api-version={}", redundancy_api(*copies))).await?;
                let missing = || ProviderError::Unknown(String::from("azure_redundancy_missing_in_answer"));
                Seen::new(copies.state(&answer).ok_or_else(missing)?, copies.is_settled(&answer))
            }
            Change::SpareDisk => self.read_disk(scope).await?,
            Change::NetworkRule { name, wanted } => {
                let answer = self.get(&format!("{scope}?api-version={NETWORK_API}")).await?;
                let rules = network_rule::state(&answer["properties"]["securityRules"], name, wanted.as_ref());
                let missing = || ProviderError::Unknown(String::from("azure_rules_missing_in_answer"));
                Seen::new(rules.ok_or_else(missing)?, settled(&answer))
            }
            Change::RoleGrant { assignment } => self.read_role(scope, assignment).await?,
            Change::Capacity { api, .. } => {
                let answer = self.get(&format!("{scope}?api-version={api}")).await?;
                Seen::new(answer["sku"]["capacity"].clone(), settled(&answer))
            }
            Change::Replicas { .. } => {
                let answer = self.get(&format!("{scope}?api-version={APP_API}")).await?;
                let missing = || ProviderError::Unknown(String::from("azure_scale_missing_in_answer"));
                Seen::new(replicas(&answer["properties"]).ok_or_else(missing)?, settled(&answer))
            }
            Change::Revision { to } => self.read_revision(scope, to).await?,
            Change::Restart { since } => {
                let (mut started, mut all_run) = (Vec::new(), true);
                for revision in self.active_revisions(scope).await? {
                    let path = format!("{scope}/revisions/{revision}/replicas?api-version={APP_API}");
                    for replica in self.list(&path).await? {
                        let state = &replica["properties"];
                        let at = state["createdTime"].as_str().and_then(parse_rfc3339_epoch_secs);
                        started.push(at.ok_or_else(|| {
                            ProviderError::Unknown(String::from("azure_replica_without_a_start_time"))
                        })?);
                        all_run &= state["runningState"] == "Running";
                    }
                }
                Seen::new(restarted(&started, *since), all_run)
            }
            Change::Rollout { .. } | Change::Copies { .. } | Change::AppVersion { .. } => self.read_app(scope, change).await?,
            Change::Reboot { machine: false } => {
                let answer = self.get(&format!("{scope}?api-version={WEB_API}")).await?;
                let state = answer.pointer("/properties/state").and_then(Value::as_str);
                Seen::new(json!(state.map(str::to_ascii_lowercase)), true)
            }
            Change::Power { .. } | Change::Reboot { machine: true } => {
                let path = format!("{scope}/instanceView?api-version={VM_API}");
                let answer = self.get(&path).await?;
                let state = answer["statuses"].as_array().into_iter().flatten().find_map(|status| {
                    status["code"].as_str().and_then(|code| code.strip_prefix("PowerState/"))
                });
                Seen::new(json!(state), true)
            }
            Change::Failover => {
                let answer = self.get(&format!("{scope}?api-version={POSTGRES_API}")).await?;
                Seen::new(json!(zones(&answer["properties"])), true)
            }
            Change::Task { run, .. } => {
                let path = format!("{}&$expand=instanceView", task_path(scope, run));
                let answer = match self.get(&path).await {
                    Err(ProviderError::Refused(reason)) if reason.starts_with("azure_404") => {
                        return Ok(Seen::new(Value::Null, true))
                    }
                    answer => answer?,
                };
                let view = &answer["properties"]["instanceView"];
                let (value, settled) = match view["executionState"].as_str().unwrap_or("") {
                    "Succeeded" if view["exitCode"].as_i64().unwrap_or(0) == 0 => {
                        (TASK_SUCCEEDED, true)
                    }
                    "Succeeded" | "Failed" | "TimedOut" | "Canceled" => (TASK_FAILED, true),
                    // Azure could not even start it.
                    _ if answer["properties"]["provisioningState"] == "Failed" => {
                        (TASK_FAILED, true)
                    }
                    _ => ("running", false),
                };
                let text = |name: &str| tail(view[name].as_str().unwrap_or(""));
                let report = json!({
                    "exit_code": view["exitCode"], "state": view["executionState"],
                    "output": text("output"), "error": text("error"),
                });
                Seen { value: json!(value), settled, report }
            }
        })
    }

    /// The virtual network, the servers behind the gateway, and how far Azure is with the deployment.
    async fn read_gateway(&self, scope: &str, servers: &[String]) -> Result<Seen, ProviderError> {
        let network = self.get(&format!("{scope}?api-version={NETWORK_API}")).await?;
        let missing = || ProviderError::Unknown(String::from("azure_subnets_missing_in_answer"));
        let mut value = waf_gateway::state(&network["properties"]).ok_or_else(missing)?;
        value["_backends"] = json!(self.addresses_in(scope, servers).await?);
        let stack = match self.get(&format!("{}?api-version={STACK_API}", stack_path(scope))).await {
            Err(ProviderError::Refused(reason)) if reason.starts_with("azure_404") => return Ok(Seen::new(value, true)),
            answer => answer?,
        };
        let state = stack["properties"]["provisioningState"].as_str().unwrap_or("").to_ascii_lowercase();
        let done = state == "succeeded";
        // A deployment that broke off can leave parts behind before the subnet exists.
        let attached = done && value["gateway"]["attached"] == true;
        value["gateway"] = json!({"subnet": value["gateway"]["subnet"], "attached": attached});
        let error = &stack["properties"]["error"];
        let text = |name: &str| error[name].as_str().unwrap_or("");
        // The first cause is deeper than the general sentence.
        let cause = error["details"][0]["message"].as_str().unwrap_or(text("message"));
        let reason: String = format!("azure_deployment_failed:{}: {cause}", text("code")).chars().take(MAX_REASON_CHARS).collect();
        let settled = done || matches!(state.as_str(), "failed" | "canceled");
        Ok(Seen { value, settled, report: if settled && !done { json!(reason) } else { Value::Null } })
    }

    /// The private address of each server inside this virtual network.
    async fn addresses_in(&self, network: &str, servers: &[String]) -> Result<Vec<String>, ProviderError> {
        let refused = |code: &str| ProviderError::Refused(String::from(code));
        let subscription = network.split('/').nth(2).unwrap_or("");
        let inside = format!("{}/subnets/", network.to_ascii_lowercase());
        let own = format!("/subscriptions/{subscription}/").to_ascii_lowercase();
        let mut addresses = Vec::new();
        for server in servers {
            let path = arm_scope(server, subscription).ok_or_else(|| refused("a_server_is_in_another_subscription"))?;
            let machine = self.get(&format!("{path}?api-version={VM_API}")).await?;
            let mut address = None;
            for card in machine["properties"]["networkProfile"]["networkInterfaces"].as_array().into_iter().flatten() {
                let card = card["id"].as_str().filter(|id| id.to_ascii_lowercase().starts_with(&own));
                let card = card.ok_or_else(|| refused("a_server_has_an_unknown_network_card"))?;
                let answer = self.get(&format!("{card}?api-version={NETWORK_API}")).await?;
                let configurations = answer["properties"]["ipConfigurations"].as_array().cloned().unwrap_or_default();
                let found = configurations.iter().map(|one| &one["properties"]).find(|fields| {
                    let subnet = fields["subnet"]["id"].as_str().unwrap_or("").to_ascii_lowercase();
                    subnet.starts_with(&inside) && fields["privateIPAddress"].is_string()
                });
                address = address.or_else(|| found.and_then(|fields| fields["privateIPAddress"].as_str().map(String::from)));
            }
            addresses.push(address.ok_or_else(|| refused("a_server_is_not_in_this_virtual_network"))?);
        }
        Ok(addresses)
    }

    /// Asks Azure for `value`. Azure may still work on it when this returns.
    pub(crate) async fn write(
        &self,
        scope: &str,
        change: &Change,
        value: &Value,
        now: &Value,
    ) -> Result<Option<String>, ProviderError> {
        let (method, path, body) = match change {
            Change::Tag { name, .. } => {
                let (operation, value) =
                    if value.is_null() { ("Delete", now) } else { ("Merge", value) };
                let mut tags = serde_json::Map::new();
                tags.insert(name.clone(), value.clone());
                let body = json!({"operation": operation, "properties": {"tags": tags}});
                (Method::PATCH, format!("{scope}{TAGS}"), body)
            }
            Change::Setting { part, api, pointer, write, .. } => {
                let path = format!("{scope}{part}?api-version={api}");
                let (method, mut body) = self.document(&path, *write).await?;
                put_at(&mut body, pointer, value);
                (method, path, body)
            }
            Change::PublicNetwork { api, pointer } => {
                let mut body = json!({});
                put_at(&mut body, pointer, &value["publicNetworkAccess"]);
                (Method::PATCH, format!("{scope}?api-version={api}"), body)
            }
            // One request changes all rules or none, and carries every other rule as it is.
            Change::OpenPort { port } => {
                let path = format!("{scope}?api-version={NETWORK_API}");
                let mut group = self.get(&path).await?;
                open_port::put(&mut group, *port, value, now)
                    .map_err(|code| ProviderError::Unknown(String::from(code)))?;
                let tag = group["etag"].as_str().map(String::from);
                let sent = self.call_when(Method::PUT, &path, &group, tag.as_deref()).await;
                return sent.map(|(_, work)| work);
            }
            Change::NetworkRule { name, .. } => {
                let path = format!("{scope}?api-version={NETWORK_API}");
                let mut group = self.get(&path).await?;
                network_rule::put(&mut group, name, value, now)
                    .map_err(|code| ProviderError::Unknown(String::from(code)))?;
                let tag = group["etag"].as_str().map(String::from);
                let sent = self.call_when(Method::PUT, &path, &group, tag.as_deref()).await;
                return sent.map(|(_, work)| work);
            }
            Change::AppSize => {
                let path = format!("{scope}?api-version={APP_API}");
                let containers = app_size::containers(&self.get(&path).await?, value);
                let changed = || ProviderError::Unknown(String::from("the_containers_changed_meanwhile"));
                // As above, Azure has to choose the name of the new revision.
                let template = json!({"containers": containers.ok_or_else(changed)?, "revisionSuffix": null});
                (Method::PATCH, path, json!({"properties": {"template": template}}))
            }
            Change::Redundancy(copies) => {
                (Method::PATCH, format!("{scope}?api-version={}", redundancy_api(*copies)), copies.body(value))
            }
            Change::SpareDisk => return self.write_disk(scope, value).await,
            Change::RoleGrant { assignment } => return self.write_role(scope, assignment, value).await.map(|()| None),
            // The same for the rules of a firewall policy.
            Change::WafRules { against, .. } => {
                let path = format!("{scope}?api-version={NETWORK_API}");
                let mut policy = self.get(&path).await?;
                waf_rules::put(&mut policy, against, value, now)
                    .map_err(|code| ProviderError::Unknown(String::from(code)))?;
                let tag = policy["etag"].as_str().map(String::from);
                let sent = self.call_when(Method::PUT, &path, &policy, tag.as_deref()).await;
                return sent.map(|(_, work)| work);
            }
            Change::Diagnostics { part, workspace, .. } => {
                return self.write_diagnostics(scope, part, workspace, value, now).await.map(|()| None)
            }
            Change::WafGateway { .. } if value["gateway"].is_null() => {
                let path = format!(
                    "{}?api-version={STACK_API}&unmanageAction.Resources=delete\
                     &unmanageAction.ResourceGroups=detach&unmanageAction.ManagementGroups=detach",
                    stack_path(scope)
                );
                (Method::DELETE, path, Value::Null)
            }
            Change::WafGateway { against, effect, .. } => {
                let network = self.get(&format!("{scope}?api-version={NETWORK_API}")).await?;
                let subnet = &value["gateway"]["subnet"];
                let body = waf_gateway::stack(scope, &network["location"], subnet, &now["_backends"], against, *effect);
                (Method::PUT, format!("{}?api-version={STACK_API}", stack_path(scope)), body)
            }
            Change::Capacity { api, write, .. } => {
                let path = format!("{scope}?api-version={api}");
                let (method, whole) = self.document(&path, Write::Replace).await?;
                let mut body = whole;
                body["sku"]["capacity"] = value.clone();
                match write {
                    Write::Patch => (Method::PATCH, path, json!({"sku": body["sku"]})),
                    _ => (method, path, body),
                }
            }
            Change::Replicas { .. } => {
                let scale = json!({"minReplicas": value["min"], "maxReplicas": value["max"]});
                // Azure makes a new revision. With a name that the template fixed, it would be refused,
                // because the running revision already has that name.
                let body = json!({"properties": {"template": {"scale": scale, "revisionSuffix": null}}});
                (Method::PATCH, format!("{scope}?api-version={APP_API}"), body)
            }
            Change::Revision { .. } => {
                let body = self.revision_body(scope, value).await?;
                (Method::PATCH, format!("{scope}?api-version={APP_API}"), body)
            }
            // With several active revisions, each serves a part of the requests.
            Change::Restart { .. } => {
                for revision in self.active_revisions(scope).await? {
                    let path = format!("{scope}/revisions/{revision}/restart?api-version={APP_API}");
                    self.call(Method::POST, &path, &Value::Null).await?;
                }
                return Ok(None);
            }
            Change::Rollout { .. } | Change::Copies { .. } | Change::AppVersion { .. } => {
                return self.write_app(scope, change, value).await.map(|()| None)
            }
            Change::Reboot { machine } => {
                let api = if *machine { VM_API } else { WEB_API };
                (Method::POST, format!("{scope}/restart?api-version={api}"), Value::Null)
            }
            Change::Power { .. } => {
                let verb = if value == "running" { "start" } else { "deallocate" };
                (Method::POST, format!("{scope}/{verb}?api-version={VM_API}"), Value::Null)
            }
            Change::Failover => {
                let body = json!({"restartWithFailover": true, "failoverMode": "PlannedFailover"});
                (Method::POST, format!("{scope}/restart?api-version={POSTGRES_API}"), body)
            }
            // [`Self::start_task`] does this, because it needs the stored task.
            Change::Task { .. } => {
                return Err(ProviderError::Refused(String::from("a_task_has_no_value_to_write")))
            }
        };
        self.call_when(method, &path, &body, None).await.map(|(_, work)| work)
    }

    /// Every entry of a list. A list with too many pages is never taken for the whole.
    async fn list(&self, path: &str) -> Result<Vec<Value>, ProviderError> {
        let incomplete = || ProviderError::Unknown(String::from("azure_list_incomplete"));
        let (mut all, mut path) = (Vec::new(), path.to_string());
        for _ in 0..MAX_LIST_PAGES {
            let mut answer = self.get(&path).await?;
            match answer["value"].take() {
                Value::Array(page) => all.extend(page),
                _ => return Err(incomplete()),
            }
            let Some(next) = answer["nextLink"].as_str().filter(|next| !next.is_empty()) else {
                return Ok(all);
            };
            // The token goes to this address, so it must be the same service.
            let next = next.strip_prefix(self.base.as_str()).filter(|next| next.starts_with('/'));
            path = next.ok_or_else(incomplete)?.to_string();
        }
        Err(incomplete())
    }

    /// The names of the revisions of a container app that can serve requests.
    async fn active_revisions(&self, scope: &str) -> Result<Vec<String>, ProviderError> {
        let all = self.list(&format!("{scope}/revisions?api-version={APP_API}")).await?;
        let active = all.iter().filter(|revision| revision["properties"]["active"] == true);
        Ok(active.filter_map(|revision| revision["name"].as_str().map(String::from)).collect())
    }

    /// Whether the machine can run a task now. Returns its location.
    pub(crate) async fn task_machine(&self, scope: &str) -> Result<Value, ProviderError> {
        let path = format!("{scope}?api-version={VM_API}&$expand=instanceView");
        let machine = self.get(&path).await?;
        machine_is_ready(&machine).map_err(|code| ProviderError::Refused(String::from(code)))?;
        Ok(machine["location"].clone())
    }

    /// Starts a script on the machine and returns before it ends.
    pub(crate) async fn start_task(
        &self,
        scope: &str,
        run: &str,
        script: &str,
        timeout_s: u64,
    ) -> Result<(), ProviderError> {
        let location = self.task_machine(scope).await?;
        let body = json!({"location": location, "properties": {
            "source": {"script": script}, "asyncExecution": true,
            // A minute more than the script's own limit, so the script can clean up.
            "timeoutInSeconds": timeout_s + 60,
        }});
        self.call(Method::PUT, &task_path(scope, run), &body).await.map(|_| ())
    }

    /// Removes the finished command, because Azure keeps only a few for each machine.
    pub(crate) async fn forget_task(&self, scope: &str, run: &str) -> Result<(), ProviderError> {
        self.call(Method::DELETE, &task_path(scope, run), &Value::Null).await.map(|_| ())
    }

    async fn document(&self, path: &str, write: Write) -> Result<(Method, Value), ProviderError> {
        Ok(match write {
            Write::Patch => (Method::PATCH, json!({})),
            Write::Replace => (Method::PUT, self.get(path).await?),
            Write::Put => (Method::PUT, json!({})),
            Write::Parameter => (Method::PUT, json!({"properties": {"source": "user-override"}})),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::missing_right;

    #[test]
    fn a_refusal_names_the_right_that_is_missing() {
        let linked = "The client has permission to perform action 'microsoft.insights/diagnosticSettings/write' on scope 'a'; \
            however, it does not have permission to perform action(s) 'Microsoft.OperationalInsights/workspaces/sharedKeys/action' on the linked scope(s) 'b'";
        assert_eq!(missing_right(linked).as_deref(), Some("Microsoft.OperationalInsights/workspaces/sharedKeys/action:Log Analytics Contributor"));
        for other in ["", "no right is named", "to perform action '<script>'"] {
            assert_eq!(missing_right(other), None, "{other}");
        }
    }
}
