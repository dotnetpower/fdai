//! Changes Azure resources for approved runs.
//!
//! Every action here is reversible: the value before the change is read first, and a rollback
//! restores it only while the resource still holds the value that this executor wrote.

use fdai_agents::change::{find_tag, zones, Change, Write, DRILL_ALLOWED, DRILL_TAG};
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
const CALL_TIMEOUT: Duration = Duration::from_secs(6);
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
        let token = self.bearer().await?;
        let uri = format!("{}{path}", self.base);
        let payload = if body.is_null() { Vec::new() } else { body.to_string().into_bytes() };
        let request = Request::builder()
            .method(method)
            .uri(uri)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/json")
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
            let body = Limited::new(answer.into_body(), MAX_ANSWER_BYTES)
                .collect()
                .await
                .map_err(|_| "azure_answer_incomplete")?
                .to_bytes();
            Ok::<_, &str>((status, serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null)))
        };
        let (status, answer) = tokio::time::timeout(CALL_TIMEOUT, exchange)
            .await
            .unwrap_or(Err("azure_timeout"))
            .map_err(|reason| ProviderError::Unknown(String::from(reason)))?;
        let code: String = answer["error"]["code"].as_str().unwrap_or("").chars().take(80).collect();
        match status {
            200..=299 => Ok(answer),
            408 | 409 | 429 | 500..=599 => Err(ProviderError::Unknown(format!("azure_{status}:{code}"))),
            _ => Err(ProviderError::Refused(format!("azure_{status}:{code}"))),
        }
    }

    async fn get(&self, path: &str) -> Result<Value, ProviderError> {
        self.call(Method::GET, path, &Value::Null).await
    }

    async fn tag(&self, scope: &str, name: &str) -> Result<Value, ProviderError> {
        let answer = self.get(&format!("{scope}{TAGS}")).await?;
        if !answer["properties"]["tags"].is_object() {
            return Err(ProviderError::Unknown(String::from("azure_tags_missing_in_answer")));
        }
        Ok(find_tag(&answer["properties"]["tags"], name))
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
                Seen { value: self.tag(scope, name).await?, settled: true }
            }
            Change::Setting { part, api, pointer, absent, .. } => {
                let answer = self.get(&format!("{scope}{part}?api-version={api}")).await?;
                let known = answer.pointer(pointer).filter(|value| !value.is_null());
                Seen { value: known.unwrap_or(absent).clone(), settled: settled(&answer) }
            }
            Change::Capacity { api, .. } => {
                let answer = self.get(&format!("{scope}?api-version={api}")).await?;
                Seen { value: answer["sku"]["capacity"].clone(), settled: settled(&answer) }
            }
            Change::Power { .. } => {
                let path = format!("{scope}/instanceView?api-version={VM_API}");
                let answer = self.get(&path).await?;
                let state = answer["statuses"].as_array().into_iter().flatten().find_map(|status| {
                    status["code"].as_str().and_then(|code| code.strip_prefix("PowerState/"))
                });
                Seen { value: json!(state), settled: true }
            }
            Change::Failover => {
                let answer = self.get(&format!("{scope}?api-version={POSTGRES_API}")).await?;
                Seen { value: json!(zones(&answer["properties"])), settled: true }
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
    ) -> Result<(), ProviderError> {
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
            Change::Capacity { api, write, .. } => {
                let path = format!("{scope}?api-version={api}");
                let (method, whole) = self.document(&path, Write::Replace).await?;
                let mut body = whole;
                body["sku"]["capacity"] = value.clone();
                match write {
                    Write::Patch => (Method::PATCH, path, json!({"sku": body["sku"]})),
                    Write::Replace => (method, path, body),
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
        };
        self.call(method, &path, &body).await.map(|_| ())
    }

    async fn document(&self, path: &str, write: Write) -> Result<(Method, Value), ProviderError> {
        Ok(match write {
            Write::Patch => (Method::PATCH, json!({})),
            Write::Replace => (Method::PUT, self.get(path).await?),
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
