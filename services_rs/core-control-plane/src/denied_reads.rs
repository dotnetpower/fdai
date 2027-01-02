// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads for a question that Azure refused because the reader identity lacks a role: which identity, which
//! role, and where. A person can lend their own Azure sign-in to one question. Then only the refused reads are
//! made once more with it. That sign-in is held in memory for this one request, and it is never stored,
//! written to a log or kept in a cache.

use fdai_http_runtime::serde_json::{self, json, Value};
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};

/// The header that carries the sign-in of a person from the Console for one question.
pub(crate) const PERSON_HEADER: &str = "x-fdai-azure-once";
pub(crate) const INSIDE_A_CLUSTER: &str = "Azure Kubernetes Service RBAC Reader";
/// Reads the metrics in an Azure Monitor workspace, which the general reader roles do not cover.
pub(crate) const OF_METRICS: &str = "Monitoring Data Reader";
/// Reads the data of every database of an Azure Data Explorer cluster. It is a role of the cluster and not of Azure.
pub(crate) const OF_DATA_EXPLORER: &str = "AllDatabasesViewer";
/// The narrowest built-in roles for some answers of Azure: the verdict of Network Watcher, the health of the servers
/// behind a gateway, the record of a start, and which settings differ between two slots. They can change things too, so FDAI never gets them: only a person
/// lends their own right for one question.
const OF_NETWORKS: &str = "Network Contributor";
const OF_MACHINES: &str = "Virtual Machine Contributor";
const OF_SITES: &str = "Website Contributor";
const OF_CLUSTERS: &str = "Azure Kubernetes Service Contributor Role";
const ONLY_LENT: [&str; 4] = [OF_NETWORKS, OF_MACHINES, OF_SITES, OF_CLUSTERS];
const MOST: usize = 6;
/// Before the ID that a workspace has in the log service. The Console knows its place in Azure.
const WORKSPACE: &str = "workspace:";

/// One refused read. The role is the narrowest built-in one that FDAI gives for such a read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Denied {
    pub principal: String,
    /// The sign-in of a person, as on a developer's computer, and not a managed identity.
    pub is_person: bool,
    pub role: &'static str,
    pub scope: String,
    pub action: String,
    /// What the person has to agree to first, for commands inside a machine.
    pub detail: Value,
}

impl Denied {
    /// The sign-in of a person is for Azure Resource Manager. A cluster and the log service want another one.
    pub(crate) fn lendable(&self) -> bool {
        ![INSIDE_A_CLUSTER, OF_METRICS, OF_DATA_EXPLORER].contains(&self.role) && !self.scope.starts_with(WORKSPACE)
    }

    pub(crate) fn to_json(&self) -> Value {
        json!({"principal": self.principal, "is_person": self.is_person, "role": self.role, "scope": self.scope, "action": self.action, "lendable": self.lendable(), "only_lent": ONLY_LENT.contains(&self.role), "detail": self.detail})
    }
}

struct Look {
    denied: Mutex<Vec<Denied>>,
    person: Option<String>,
}

tokio::task_local! {
    static LOOK: Arc<Look>;
}

/// Does `work` and collects what Azure refused meanwhile, also when the work ends early.
pub(crate) async fn collect<F: Future>(person: Option<&str>, work: F) -> (F::Output, Vec<Denied>) {
    let look = Arc::new(Look { denied: Mutex::new(Vec::new()), person: person.map(String::from) });
    let done = LOOK.scope(Arc::clone(&look), work).await;
    let denied = std::mem::take(&mut *look.denied.lock().unwrap_or_else(PoisonError::into_inner));
    (done, denied)
}

/// The lent sign-in, while a refused read is made once more with it. What it finds must not be cached.
pub(crate) fn person() -> Option<String> {
    LOOK.try_with(|look| look.person.clone()).ok().flatten()
}

fn add(one: Denied) {
    let _ = LOOK.try_with(|look| {
        let mut all = look.denied.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() < MOST && !all.iter().any(|known| (known.role, known.scope.to_ascii_lowercase()) == (one.role, one.scope.to_ascii_lowercase())) {
            all.push(one);
        }
    });
}

fn claims(token: &str) -> Value {
    let payload = token.split('.').nth(1).and_then(crate::azure_log_observer_telemetry::decode_base64url_segment);
    payload.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
}

/// The object ID of the account of a token, and whether it is a person. Azure checks the token itself.
pub(crate) fn account_of(token: &str) -> (String, bool) {
    let claims = claims(token);
    let is_person = claims["idtyp"] == "user" || (claims["idtyp"].is_null() && claims["scp"].is_string());
    (claims["oid"].as_str().unwrap_or("").to_string(), is_person)
}

/// Whether this is a token of Azure Resource Manager that is still good. Azure checks its signature.
pub(crate) fn is_for_azure(token: &str) -> bool {
    let claims = claims(token);
    let audience = claims["aud"].as_str().unwrap_or("").trim_end_matches('/');
    ["https://management.azure.com", "https://management.core.windows.net", "797f4846-ba00-4fd7-ba43-dac1f8f63013"].contains(&audience)
        && claims["exp"].as_i64().is_some_and(|end| end > fdai_contracts::digest::now_unix_secs_i64())
}

/// The quoted text behind `before`.
fn quoted<'a>(text: &'a str, before: &str) -> Option<&'a str> {
    let rest = &text[text.find(before)? + before.len()..];
    rest.split('\'').nth(1).filter(|found| !found.is_empty())
}

/// The role for an action, or nothing when none of the reader roles of FDAI covers it.
fn role_for(action: &str) -> Option<&'static str> {
    let action = action.to_ascii_lowercase();
    let of = |space: &str| action.starts_with(space);
    if action.contains("/listclusterusercredential/") {
        return Some("Azure Kubernetes Service Cluster User Role");
    }
    if of("microsoft.costmanagement/") || of("microsoft.consumption/") {
        return Some("Cost Management Reader");
    }
    if of("microsoft.operationalinsights/") && !action.ends_with("/workspaces/read") {
        return Some("Log Analytics Reader");
    }
    if of("microsoft.network/networkwatchers/") && (action.ends_with("/ipflowverify/action") || action.ends_with("/nexthop/action")) {
        return Some(OF_NETWORKS);
    }
    if of("microsoft.network/applicationgateways/") && action.ends_with("/backendhealth/action") {
        return Some(OF_NETWORKS);
    }
    if of("microsoft.compute/virtualmachines/") && action.ends_with("/retrievebootdiagnosticsdata/action") {
        return Some(OF_MACHINES);
    }
    if action.eq_ignore_ascii_case(fdai_domain_core::conversation_grounding::vm_inside::ACTION) {
        return Some(OF_MACHINES);
    }
    if action.eq_ignore_ascii_case(fdai_domain_core::conversation_grounding::inside_looks::IN_CLUSTER) {
        return Some(OF_CLUSTERS);
    }
    if of("microsoft.web/sites/") && action.ends_with("/slotsdiffs/action") {
        return Some(OF_SITES);
    }
    if !action.ends_with("/read") {
        return None;
    }
    Some(if of("microsoft.insights/") {
        "Monitoring Reader"
    } else if of("microsoft.security/") {
        "Security Reader"
    } else if of("microsoft.keyvault/") {
        "Key Vault Reader"
    } else {
        "Reader"
    })
}

/// The resource group of a resource for the general reader roles: the next question is about its neighbour. A
/// cluster, a vault and a workspace stay alone.
fn place_for(role: &str, scope: &str) -> String {
    if scope.starts_with(WORKSPACE) {
        return scope.to_string();
    }
    let parts: Vec<&str> = scope.trim_matches('/').split('/').collect();
    let keep = match role {
        "Cost Management Reader" | "Security Reader" => 2,
        "Reader" | "Monitoring Reader" | OF_NETWORKS | OF_MACHINES | OF_SITES => 4,
        // .../providers/<namespace>/<type>/<name>, without what hangs below it.
        _ => 8,
    };
    format!("/{}", parts[..parts.len().min(keep)].join("/"))
}

/// The place that a request is about, when the refusal does not name it.
fn place_of(url: &str) -> Option<String> {
    let path = url.split('?').next()?.split("://").nth(1)?;
    if let Some(id) = path.strip_prefix("api.loganalytics.io/v1/workspaces/").and_then(|rest| rest.split('/').next()) {
        return Some(format!("{WORKSPACE}{id}"));
    }
    let at = path.to_ascii_lowercase().find("/subscriptions/")?;
    let whole = &path[at..];
    // A query about a resource hangs below it as another provider.
    let end = whole.match_indices("/providers/").nth(1).map_or(whole.len(), |(end, _)| end);
    Some(whole[..end].trim_end_matches("/query").to_string())
}

/// What a request needs when the refusal names no action.
fn action_of(url: &str) -> &'static str {
    let url = url.to_ascii_lowercase();
    if url.contains("/providers/microsoft.costmanagement/") {
        "Microsoft.CostManagement/query/read"
    } else if url.contains("api.loganalytics.io") || url.split('?').next().is_some_and(|path| path.ends_with("/query")) {
        "Microsoft.OperationalInsights/workspaces/query/read"
    } else {
        ""
    }
}

/// Looks at a refusal of Azure. One that a role does not solve, such as a firewall or a deny assignment, is left out.
pub(crate) fn note(status: u16, url: &str, body: &[u8], token: &str) {
    if !matches!(status, 401 | 403) || LOOK.try_with(|_| ()).is_err() {
        return;
    }
    let text = String::from_utf8_lossy(body);
    let about_a_role = ["AuthorizationFailed", "does not have authorization", "InsufficientAccessError", "RBACAccessDenied"].iter().any(|word| text.contains(word));
    if !about_a_role || text.contains("deny assignment") {
        return;
    }
    let action = quoted(&text, "perform action ").unwrap_or_else(|| action_of(url));
    let (Some(role), (account, is_person)) = (role_for(action), account_of(token)) else { return };
    let principal = quoted(&text, "with object id ").map_or(account, String::from);
    let Some(scope) = quoted(&text, "over scope ").filter(|scope| scope.starts_with('/')).map(String::from).or_else(|| place_of(url)) else {
        return;
    };
    add(Denied { principal, is_person, role, scope: place_for(role, &scope), action: action.to_string(), detail: Value::Null });
}

/// Azure refused the metrics in a workspace. Its answer does not say what is missing.
pub(crate) fn note_metrics_of(store: &str, token: &str) {
    let (principal, is_person) = account_of(token);
    add(Denied { principal, is_person, role: OF_METRICS, scope: store.to_string(), action: String::from("Microsoft.Monitor/accounts/data/metrics/read"), detail: Value::Null });
}

/// Data Explorer refused. Its own roles decide there, and not those of Azure.
pub(crate) fn note_data_explorer(cluster: &str, token: &str) {
    let (principal, is_person) = account_of(token);
    add(Denied { principal, is_person, role: OF_DATA_EXPLORER, scope: cluster.to_string(), action: String::new(), detail: Value::Null });
}

/// Nothing was refused: commands inside a machine or a pod wait for the person, who runs them with their own right.
pub(crate) fn note_inside(target: &str, token: &str, detail: Value) {
    use fdai_domain_core::conversation_grounding::{inside_looks, vm_inside};
    let (principal, is_person) = account_of(token);
    let (role, action) = if target.to_ascii_lowercase().contains("/managedclusters/") { (OF_CLUSTERS, inside_looks::IN_CLUSTER) } else { (OF_MACHINES, vm_inside::ACTION) };
    add(Denied { principal, is_person, role, scope: target.to_string(), action: String::from(action), detail });
}

/// The cluster itself refused, which only says what is missing and not where.
pub(crate) fn note_inside_a_cluster(cluster: &str, token: &str) {
    let (principal, is_person) = account_of(token);
    add(Denied { principal, is_person, role: INSIDE_A_CLUSTER, scope: cluster.to_string(), action: String::new(), detail: Value::Null });
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

    const GROUP: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a";

    fn token(claims: &Value) -> String {
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims.to_string()))
    }

    async fn denied(status: u16, url: &str, body: &str) -> Vec<Denied> {
        let own = token(&json!({"oid": "from-token", "idtyp": "app"}));
        collect(None, async { note(status, url, body.as_bytes(), &own) }).await.1
    }

    #[tokio::test]
    async fn a_refusal_names_the_identity_the_role_and_the_place() {
        let vm = format!("{GROUP}/providers/Microsoft.Compute/virtualMachines/vm-a");
        let said = |action: &str, scope: &str| {
            format!("{{\"error\":{{\"code\":\"AuthorizationFailed\",\"message\":\"The client 'x' with object id 'abc' does not have authorization to perform action '{action}' over scope '{scope}' or the scope is invalid.\"}}}}")
        };
        let of = |found: Vec<Denied>| found.into_iter().map(|d| (d.principal, d.role, d.scope)).collect::<Vec<_>>();
        let metrics = of(denied(403, "https://management.azure.com/x", &said("Microsoft.Insights/metrics/read", &format!("{vm}/providers/Microsoft.Insights/metrics/a"))).await);
        assert_eq!(metrics, [(String::from("abc"), "Monitoring Reader", String::from(GROUP))]);
        let cluster = format!("{GROUP}/providers/Microsoft.ContainerService/managedClusters/aks-a");
        let file = of(denied(403, "https://management.azure.com/x", &said("Microsoft.ContainerService/managedClusters/listClusterUserCredential/action", &cluster)).await);
        assert_eq!(file, [(String::from("abc"), "Azure Kubernetes Service Cluster User Role", cluster)]);
        // The verdict of Network Watcher needs a role that could also change networks. It is lent and never given.
        let verdict = denied(403, "https://management.azure.com/x", &said("Microsoft.Network/networkWatchers/ipFlowVerify/action", &format!("{GROUP}/providers/Microsoft.Network/networkWatchers/nw-a"))).await;
        assert_eq!((verdict[0].role, verdict[0].scope.as_str(), &verdict[0].to_json()["only_lent"]), (OF_NETWORKS, GROUP, &json!(true)));
        let boot = denied(403, "https://management.azure.com/x", &said("Microsoft.Compute/virtualMachines/retrieveBootDiagnosticsData/action", &vm)).await;
        assert_eq!((boot[0].role, &boot[0].to_json()["only_lent"]), (OF_MACHINES, &json!(true)));
        let slots = denied(403, "https://management.azure.com/x", &said("Microsoft.Web/sites/slotsdiffs/action", &format!("{GROUP}/providers/Microsoft.Web/sites/shop"))).await;
        assert_eq!((slots[0].role, slots[0].scope.as_str(), &slots[0].to_json()["only_lent"]), (OF_SITES, GROUP, &json!(true)));
        // No reader role allows a change or the keys of an account.
        assert!(denied(403, "https://management.azure.com/x", &said("Microsoft.Storage/storageAccounts/listKeys/action", &vm)).await.is_empty());
    }

    #[tokio::test]
    async fn a_refusal_without_a_place_takes_it_from_the_request() {
        let workspace = format!("{GROUP}/providers/Microsoft.OperationalInsights/workspaces/log-a");
        let found = denied(403, &format!("https://api.loganalytics.io/v1{workspace}/query"), "{\"error\":{\"code\":\"InsufficientAccessError\"}}").await;
        assert_eq!((found[0].principal.as_str(), found[0].role, &found[0].scope), ("from-token", "Log Analytics Reader", &workspace));
        assert!(found[0].lendable());
        let by_id = denied(403, "https://api.loganalytics.io/v1/workspaces/abc/query", "{\"error\":{\"code\":\"InsufficientAccessError\"}}").await;
        assert_eq!((by_id[0].scope.as_str(), by_id[0].lendable()), ("workspace:abc", false));
        let url = "https://management.azure.com/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.CostManagement/query?api-version=1";
        let cost = denied(401, url, "{\"error\":{\"code\":\"RBACAccessDenied\"}}").await;
        assert_eq!((cost[0].role, cost[0].scope.as_str()), ("Cost Management Reader", "/subscriptions/00000000-0000-0000-0000-000000000001"));
    }

    #[tokio::test]
    async fn what_a_role_does_not_solve_is_no_missing_role() {
        for (status, body) in [(403, "{\"error\":{\"code\":\"ForbiddenByFirewall\"}}"), (404, "AuthorizationFailed"), (403, "AuthorizationFailed because of the deny assignment 'x'")] {
            assert!(denied(status, "https://management.azure.com/subscriptions/a", body).await.is_empty(), "{body}");
        }
        // Outside of a question nothing is collected.
        note(403, "https://management.azure.com/subscriptions/a", b"AuthorizationFailed", "");
    }

    #[tokio::test]
    async fn a_lent_sign_in_is_seen_only_inside_its_read() {
        assert_eq!(collect(Some("t"), async { person() }).await.0.as_deref(), Some("t"));
        assert_eq!(collect(None, async { person() }).await.0, None);
        assert_eq!(person(), None);
        let at = |aud: &str, exp: i64| is_for_azure(&token(&json!({"aud": aud, "exp": exp})));
        assert!(at("https://management.azure.com/", i64::MAX) && at("https://management.core.windows.net/", i64::MAX));
        assert!(!at("https://management.azure.com", 1) && !at("https://graph.microsoft.com", i64::MAX) && !is_for_azure("no token"));
    }
}
