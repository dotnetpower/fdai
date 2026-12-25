//! Changes Azure resources for approved runs.
//!
//! Every action here is reversible: the value before the change is read first, and a rollback
//! restores it only while the resource still holds the value that this executor wrote.

use fdai_contracts::digest::sha256_hex_raw;
use fdai_http_runtime::{model_provisioning::AzureAuthMode, KeylessAzureAdapter};
use fdai_http_runtime::http_body_util::{BodyExt as _, Full, Limited};
use fdai_http_runtime::hyper::{body::Bytes, header, Method, Request};
use fdai_http_runtime::serde_json::{self, json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ARM: &str = "https://management.azure.com";
const API_VERSION: &str = "2021-04-01";
const CALL_TIMEOUT: Duration = Duration::from_secs(6);
const MAX_ANSWER_BYTES: usize = 1024 * 1024;
/// Without a managed identity, wait before asking for a token again.
const TOKEN_RETRY: Duration = Duration::from_secs(60);

/// Actions that this executor can really perform and undo.
pub(crate) const ADAPTED_ACTIONS: &[&str] = &["remediate.tag-add"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProviderError {
    /// Azure answered that it did not accept the request, so nothing changed.
    Refused(String),
    /// Nobody can say yet whether the request had an effect. The caller tries again.
    Unknown(String),
}

/// One tag on one resource.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TagChange {
    pub(crate) scope: String,
    pub(crate) name: String,
    pub(crate) value: String,
}

impl TagChange {
    /// Accepts the tag names and values that Azure and the action type both allow.
    pub(crate) fn from_parameters(scope: String, parameters: &Value) -> Result<Self, &'static str> {
        let allowed = |text: &str, max: usize, extra: &str| {
            !text.is_empty()
                && text.len() <= max
                && text.starts_with(|c: char| c.is_ascii_alphanumeric())
                && text.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
        };
        let name = parameters["tag_name"].as_str().unwrap_or("").trim();
        let value = parameters["tag_value"].as_str().unwrap_or("").trim();
        if !allowed(name, 128, "_.:-") {
            return Err("tag_name_missing_or_invalid");
        }
        if !allowed(value, 256, "_.:@ -") {
            return Err("tag_value_missing_or_invalid");
        }
        Ok(Self { scope, name: name.to_string(), value: value.to_string() })
    }

    pub(crate) fn from_record(record: &Value) -> Option<Self> {
        let field = |name: &str| record["change"][name].as_str().map(String::from);
        Some(Self { scope: field("scope")?, name: field("tag_name")?, value: field("tag_value")? })
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({"scope": self.scope, "tag_name": self.name, "tag_value": self.value})
    }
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

    async fn call(&self, method: Method, scope: &str, body: &Value) -> Result<Value, ProviderError> {
        let token = self.bearer().await?;
        let uri = format!(
            "{}{scope}/providers/Microsoft.Resources/tags/default?api-version={API_VERSION}",
            self.base
        );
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

    /// The current value of the tag. Azure compares tag names without case.
    pub(crate) async fn tag(&self, change: &TagChange) -> Result<Option<String>, ProviderError> {
        let answer = self.call(Method::GET, &change.scope, &Value::Null).await?;
        let tags = answer["properties"]["tags"]
            .as_object()
            .ok_or_else(|| ProviderError::Unknown(String::from("azure_tags_missing_in_answer")))?;
        Ok(tags
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&change.name))
            .map(|(_, value)| value.as_str().unwrap_or("").to_string()))
    }

    async fn patch(&self, change: &TagChange, operation: &str) -> Result<(), ProviderError> {
        let mut tags = serde_json::Map::new();
        tags.insert(change.name.clone(), json!(change.value));
        let body = json!({"operation": operation, "properties": {"tags": tags}});
        self.call(Method::PATCH, &change.scope, &body).await.map(|_| ())
    }

    pub(crate) async fn add(&self, change: &TagChange) -> Result<(), ProviderError> {
        self.patch(change, "Merge").await?;
        match self.tag(change).await? {
            Some(value) if value == change.value => Ok(()),
            _ => Err(ProviderError::Unknown(String::from("azure_does_not_show_the_change_yet"))),
        }
    }

    /// Removes the tag that [`Self::add`] wrote. Returns false when somebody changed it since then,
    /// because their value must stay.
    pub(crate) async fn undo(&self, change: &TagChange) -> Result<bool, ProviderError> {
        match self.tag(change).await? {
            None => return Ok(true),
            Some(value) if value != change.value => return Ok(false),
            Some(_) => {}
        }
        self.patch(change, "Delete").await?;
        match self.tag(change).await? {
            None => Ok(true),
            Some(_) => Err(ProviderError::Unknown(String::from("azure_still_shows_the_change"))),
        }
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

    #[test]
    fn a_tag_change_needs_a_valid_name_and_value() {
        let make = |name: &str, value: &str| {
            TagChange::from_parameters(
                String::from("/subscriptions/x"),
                &json!({"tag_name": name, "tag_value": value}),
            )
        };
        assert!(make("environment", "unassigned").is_ok());
        assert!(make("", "x").is_err());
        assert!(make("environment", "").is_err());
        assert!(make("bad<name", "x").is_err());
    }
}
