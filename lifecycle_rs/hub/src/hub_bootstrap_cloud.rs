//! Active Azure cloud endpoint resolution for Bootstrap probes (sovereign-cloud safe).
//!
//! ARM calls use cloud-relative `az rest --url /subscriptions/...` (the CLI prepends the active
//! cloud's Resource Manager endpoint). Token audiences and Microsoft Graph URLs are resolved once
//! from `az cloud show` and cached; public-cloud values are only the fallback.

use serde_json::Value;
use std::process::Stdio;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::process::Command;

const PUBLIC_RESOURCE_MANAGER: &str = "https://management.azure.com/";
const PUBLIC_GRAPH: &str = "https://graph.microsoft.com/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudEndpoints {
    /// Resource Manager endpoint / token audience (trailing slash).
    pub resource_manager: String,
    /// Microsoft Graph endpoint / token audience (trailing slash).
    pub graph: String,
}

impl Default for CloudEndpoints {
    fn default() -> Self {
        Self {
            resource_manager: String::from(PUBLIC_RESOURCE_MANAGER),
            graph: String::from(PUBLIC_GRAPH),
        }
    }
}

fn normalize_endpoint(raw: &str) -> Option<String> {
    let t = raw.trim();
    if !t.starts_with("https://") || t.len() > 200 || t.contains(char::is_whitespace) {
        return None;
    }
    Some(if t.ends_with('/') { t.to_string() } else { format!("{t}/") })
}

/// Parses `az cloud show -o json` (`endpoints.resourceManager`, `endpoints.microsoftGraphResourceId`).
#[must_use]
pub fn parse_cloud_show(raw: &Value) -> CloudEndpoints {
    let ep = raw.get("endpoints").unwrap_or(raw);
    let mut out = CloudEndpoints::default();
    if let Some(rm) = ep.get("resourceManager").and_then(Value::as_str).and_then(normalize_endpoint) {
        out.resource_manager = rm;
    }
    if let Some(g) = ep
        .get("microsoftGraphResourceId")
        .and_then(Value::as_str)
        .and_then(normalize_endpoint)
    {
        out.graph = g;
    }
    out
}

impl CloudEndpoints {
    /// Absolute Graph URL for `path` (e.g. `v1.0/me`).
    #[must_use]
    pub fn graph_url(&self, path: &str) -> String {
        format!("{}{}", self.graph, path.trim_start_matches('/'))
    }

    /// Token audience for ARM (`az account get-access-token --resource`).
    #[must_use]
    pub fn arm_audience(&self) -> &str {
        self.resource_manager.trim_end_matches('/')
    }

    /// True if `url` targets this cloud's Resource Manager endpoint.
    #[must_use]
    pub fn is_arm_url(&self, url: &str) -> bool {
        url.starts_with(&self.resource_manager)
    }
}

static CACHED: OnceLock<CloudEndpoints> = OnceLock::new();

/// Resolves (once, cached) the active cloud endpoints via `az cloud show`.
pub async fn active_cloud_endpoints() -> CloudEndpoints {
    if let Some(hit) = CACHED.get() {
        return hit.clone();
    }
    if cfg!(test) || std::env::var("FDAI_DISABLE_LIVE_AZURE_PROBE").ok().as_deref() == Some("1") {
        return CloudEndpoints::default();
    }
    let mut cmd = Command::new("az");
    cmd.args(["cloud", "show", "-o", "json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let resolved = match tokio::time::timeout(Duration::from_secs(8), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => serde_json::from_slice::<Value>(&out.stdout)
            .ok()
            .map(|v| parse_cloud_show(&v)),
        _ => None,
    };
    match resolved {
        Some(ep) => CACHED.get_or_init(|| ep).clone(),
        None => CloudEndpoints::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn cloud_show_parsing_supports_sovereign_clouds_with_public_fallback() {
        let cn = parse_cloud_show(&json!({"name": "AzureChinaCloud", "endpoints": {
            "resourceManager": "https://management.chinacloudapi.cn/",
            "microsoftGraphResourceId": "https://microsoftgraph.chinacloudapi.cn"
        }}));
        assert_eq!(cn.resource_manager, "https://management.chinacloudapi.cn/");
        assert_eq!(cn.graph_url("/v1.0/me"), "https://microsoftgraph.chinacloudapi.cn/v1.0/me");
        assert_eq!(cn.arm_audience(), "https://management.chinacloudapi.cn");
        assert!(cn.is_arm_url("https://management.chinacloudapi.cn/subscriptions/x"));
        assert!(!cn.is_arm_url("https://management.azure.com/subscriptions/x"));
        let fallback = parse_cloud_show(&json!({"endpoints": {"resourceManager": "http://insecure"}}));
        assert_eq!(fallback, CloudEndpoints::default());
    }
}
