//! Changes Azure resources for approved runs.
//!
//! Every action here is reversible: the value before the change is read first, and a rollback
//! restores it only while the resource still holds the value that this executor wrote.

use fdai_agents::change::{
    find_tag, network_access, zones, Change, Write, DRILL_ALLOWED, DRILL_TAG, TASK_FAILED,
    TASK_SUCCEEDED,
};
use fdai_agents::open_port;
use fdai_agents::python_task::machine_is_ready;
use fdai_contracts::digest::sha256_hex_raw;
use fdai_http_runtime::{model_provisioning::AzureAuthMode, KeylessAzureAdapter};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ARM: &str = "https://management.azure.com";
const TAGS: &str = "/providers/Microsoft.Resources/tags/default?api-version=2021-04-01";
const VM_API: &str = "2024-07-01";
const POSTGRES_API: &str = "2024-08-01";
const NETWORK_API: &str = "2024-05-01";
const CALL_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_REPORT_CHARS: usize = 2000;
const MAX_REASON_CHARS: usize = 300;
const MAX_OPERATION_CHARS: usize = 4096;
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

/// The end of a text, cut at a character.
fn tail(text: &str) -> String {
    text.chars().skip(text.chars().count().saturating_sub(MAX_REPORT_CHARS)).collect()
}

fn task_path(scope: &str, run: &str) -> String {
    format!("{scope}/runCommands/fdai-{run}?api-version={VM_API}")
}

/// Sets one value inside a document and creates the objects on the way to it.
fn put_at(document: &mut Value, pointer: &str, value: &Value) {
    let mut slot = document;
    for name in pointer.split('/').skip(1) {
        slot = &mut slot[name];
    }
    *slot = value.clone();
}

/// Builds the Azure path of a resource from its inventory row. The neutral id contains a digest of
/// the subscription, so an id and a subscription that do not belong together are refused.
pub(crate) fn arm_scope(neutral_id: &str, subscription_id: &str) -> Option<String> {
    let subscription = subscription_id.trim().to_ascii_lowercase();
    if subscription.len() != 36 || !subscription.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let (scope, path) = neutral_id.split_once("/resource-group/")?;
    let digest = sha256_hex_raw(subscription.as_bytes());
    if scope.strip_prefix("scope-")? != digest.get(..16)? {
        return None;
    }
    let mut encoded = String::new();
    for segment in path.split('/') {
        if matches!(segment, "" | "." | "..") {
            return None;
        }
        encoded.push('/');
        for byte in segment.bytes() {
            if byte.is_ascii_alphanumeric() || b"-_.()~".contains(&byte) {
                encoded.push(char::from(byte));
            } else {
                encoded.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    Some(format!("/subscriptions/{subscription}/resourceGroups{encoded}"))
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
        let scope = format!("{ARM}/");
        let asked = adapter.acquire_bearer_token_for_mode(&scope, mode, None, None);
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
            _ => Err(ProviderError::Refused(format!("azure_{status}:{code}"))),
        }
    }

    async fn get(&self, path: &str) -> Result<Value, ProviderError> {
        self.call(Method::GET, path, &Value::Null).await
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
            Change::Capacity { api, .. } => {
                let answer = self.get(&format!("{scope}?api-version={api}")).await?;
                Seen::new(answer["sku"]["capacity"].clone(), settled(&answer))
            }
            Change::Power { .. } => {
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
    #![allow(clippy::expect_used)]
    use super::*;

    const SUBSCRIPTION: &str = "00000000-0000-0000-0000-000000000001";

    fn neutral(path: &str) -> String {
        let digest = sha256_hex_raw(SUBSCRIPTION.as_bytes());
        format!("scope-{}/resource-group/{path}", &digest[..16])
    }

    #[test]
    fn a_target_must_belong_to_its_subscription_and_stay_inside_it() {
        let vm = neutral("rg-app/providers/microsoft.compute/virtualmachines/vm-1");
        assert_eq!(
            arm_scope(&vm, SUBSCRIPTION).expect("scope"),
            format!(
                "/subscriptions/{SUBSCRIPTION}/resourceGroups/rg-app/providers/\
                 microsoft.compute/virtualmachines/vm-1"
            )
        );
        assert_eq!(arm_scope(&vm, "00000000-0000-0000-0000-000000000002"), None);
        assert_eq!(arm_scope(&vm, "../../x"), None);
        for path in ["", "rg/../other", "rg//x"] {
            assert_eq!(arm_scope(&neutral(path), SUBSCRIPTION), None);
        }
        let odd = arm_scope(&neutral("rg?api=1#x"), SUBSCRIPTION).expect("scope");
        assert!(odd.ends_with("/rg%3Fapi%3D1%23x"));
    }
}
