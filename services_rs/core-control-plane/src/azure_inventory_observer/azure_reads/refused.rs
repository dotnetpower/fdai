// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Why a storage account or a key vault refuses access. The logs name the reason, the caller and its address.
//! Without logs, the settings and the metrics leave only the reasons that are possible at all.

use super::backends::Part;
use super::*;

const STORAGE_API: &str = "2023-05-01";
const VAULT_API: &str = "2023-07-01";
const SETTINGS_API: &str = "2021-05-01-preview";
const TABLES: [(&str, &str); 4] = [("blobServices", "StorageBlobLogs"), ("fileServices", "StorageFileLogs"), ("queueServices", "StorageQueueLogs"), ("tableServices", "StorageTableLogs")];
/// What the code of a storage service means, in the words of the verdict.
const REASONS: [(&str, &str); 9] = [
    ("AuthorizationPermissionMismatch", "NO DATA ROLE: the identity signed in, but it has no data role that allows this, such as Storage Blob Data Reader or Contributor. Owner and Contributor of the account are no data roles"),
    ("AuthorizationFailure", "NETWORK: the firewall of the account does not allow this address or network. A SAS token that is limited to an address, service or action gives the same code"),
    ("KeyBasedAuthenticationNotPermitted", "KEYS ARE OFF: the account does not accept account keys and SAS tokens of them, so this application has to sign in with an identity"),
    ("PublicAccessNotPermitted", "NO PUBLIC ACCESS: the request came without any sign-in, and the account does not allow public access"),
    ("NoAuthenticationInformation", "NO SIGN-IN: the request came without a token, a key or a SAS token"),
    ("InvalidAuthenticationInfo", "WRONG TOKEN: the token is no valid one for storage, for example expired or for another service or tenant"),
    ("AuthenticationFailed", "WRONG OR EXPIRED KEY OR SAS: the signature does not fit, for example an account key that was renewed, a SAS token whose time is over, or a wrong clock"),
    ("InsufficientAccountPermissions", "ACCOUNT CLOSED FOR THIS: the account does not allow this operation now"),
    ("AuthorizationSourceIPMismatch", "SAS FOR ANOTHER ADDRESS: the SAS token is limited to other addresses"),
];

fn on(value: &Value) -> bool {
    value != &json!(false)
}

fn list(value: &Value, key: &str) -> String {
    let all: Vec<&str> = value.as_array().into_iter().flatten().filter_map(|one| one[key].as_str()).collect();
    match all.len() {
        0 => String::from("none"),
        n => format!("{}{}", all.iter().take(10).map(|one| if one.starts_with('/') { last_part(one) } else { *one }).collect::<Vec<_>>().join(", "), if n > 10 { format!(" and {} more", n - 10) } else { String::new() }),
    }
}

/// Who may enter by network, from the settings that storage accounts and vaults share.
fn door_lines(own: &Value) -> Vec<String> {
    let rules = &own["networkAcls"];
    let private = own["privateEndpointConnections"].as_array().into_iter().flatten().filter(|one| one["properties"]["privateLinkServiceConnectionState"]["status"] == "Approved").count();
    let door = if own["publicNetworkAccess"].as_str().is_some_and(|access| access.eq_ignore_ascii_case("disabled")) {
        String::from("public network access is OFF, so only private endpoints reach it")
    } else if rules["defaultAction"].as_str().is_some_and(|action| action.eq_ignore_ascii_case("deny")) {
        format!("only listed networks may enter: addresses {}, subnets {}, {}", list(&rules["ipRules"], "value"), list(&rules["virtualNetworkRules"], "id"),
            if rules["bypass"].as_str().is_some_and(|bypass| bypass.contains("AzureServices")) { "trusted Azure services may enter" } else { "trusted Azure services may not enter" })
    } else {
        String::from("every network may enter, so the network is not the reason")
    };
    vec![format!("network: {door}; private endpoints: {private}")]
}

fn storage_lines(own: &Value) -> Vec<String> {
    let mut lines = door_lines(own);
    lines.push(format!(
        "ways to sign in: account keys and SAS tokens of them {}, public access without sign-in {}",
        if on(&own["allowSharedKeyAccess"]) { "allowed" } else { "NOT allowed" }, if on(&own["allowBlobPublicAccess"]) { "allowed where a container has it" } else { "not allowed" },
    ));
    lines
}

fn vault_lines(own: &Value) -> Vec<String> {
    let mut lines = door_lines(own);
    lines.push(if own["enableRbacAuthorization"] == true {
        String::from("rights: data roles on the vault (Azure RBAC). Owner and Contributor are no data roles, and access policies count for nothing here")
    } else {
        format!("rights: access policies of the vault ({} entries). Roles on its data count for nothing here", own["accessPolicies"].as_array().map_or(0, Vec::len))
    });
    lines
}

/// What the counts of Azure leave as the kind of reason. They name no caller.
fn metric_lines(parts: &[Part]) -> Vec<String> {
    let mut all: BTreeMap<(String, String), f64> = BTreeMap::new();
    for part in parts {
        let of = |key: &str| part.of.get(key).cloned().unwrap_or_default();
        *all.entry((of("responsetype"), of("authentication"))).or_insert(0.0) += part.points.iter().map(|p| p.1).sum::<f64>();
    }
    let mut lines: Vec<(f64, String)> = all.into_iter().filter(|(_, n)| *n > 0.0).filter_map(|((kind, way), n)| {
        let low = kind.to_ascii_lowercase();
        let what = if low.contains("networkerror") {
            "the connection broke"
        } else if low.contains("authenticationerror") {
            "the sign-in was not valid"
        } else if low.contains("authorizationerror") {
            "no right to do this, or not allowed by the firewall"
        } else {
            return None;
        };
        Some((n, format!("counted: {} requests with {} ended as {kind}, {what}", round(n), if way.is_empty() { "an unknown sign-in" } else { &way })))
    }).collect();
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    lines.into_iter().map(|(_, line)| line).collect()
}

fn storage_query() -> String {
    let why = REASONS.iter().map(|(code, words)| format!("Code has '{code}', '{words}'")).collect::<Vec<_>>().join(", ");
    let tables = TABLES.iter().map(|(_, table)| *table).collect::<Vec<_>>().join(", ");
    format!(
        "union isfuzzy=true {tables} | where StatusCode in ('401', '403') \
         | summarize Times=count(), Since=min(TimeGenerated), Until=max(TimeGenerated), Operations=strcat_array(make_set(OperationName, 5), ', ') \
           by Code=StatusText, SignIn=AuthenticationType, Address=tostring(split(CallerIpAddress, ':')[0]), Identity=RequesterObjectId, App=RequesterAppId \
         | extend Why=case({why}, 'see Code') | order by Times desc | take 20"
    )
}

/// A request without a token gets 401 from a vault each time a client starts, so 401 is no failure there.
/// The older table gives a column only after its first value, so each one may be absent.
fn vault_query() -> String {
    String::from(
        "union isfuzzy=true \
         (AZKVAuditLogs | where HttpStatusCode == 403 | project TimeGenerated, OperationName, Said=ResultDescription, Address=CallerIpAddress, Identity=tostring(Identity.claim.oid), App=tostring(Identity.claim.appid), Kind=tostring(Identity.claim.idtyp)), \
         (AzureDiagnostics | where column_ifexists('httpStatusCode_d', 0.0) == 403 | project TimeGenerated, OperationName, Said=column_ifexists('ResultDescription', ''), Address=column_ifexists('CallerIPAddress', ''), \
          Identity=tostring(column_ifexists('identity_claim_oid_g', '')), App=tostring(column_ifexists('identity_claim_appid_g', '')), Kind=column_ifexists('identity_claim_idtyp_s', '')) \
         | extend Why=case(isempty(Said), 'the log holds no reason', \
           Said has_any ('not an approved private link', 'PublicNetworkAccess', 'not a trusted service', 'Client address is not authorized'), 'NETWORK: the vault does not allow this address or network', \
           Said has 'not authorized to perform action', 'NO DATA ROLE: the identity signed in, but it has no data role on the vault that allows Action, such as Key Vault Secrets User', \
           Said has_any ('access policy', 'does not have'), 'NO ACCESS POLICY: the access policies of the vault do not allow this to the identity', 'see Said'), \
           Action=extract(@\"Action: '([^']+)'\", 1, Said), Kind=case(Kind == 'user', 'person', Kind == 'app', 'application or managed identity', '') \
         | summarize Times=count(), Since=min(TimeGenerated), Until=max(TimeGenerated), Operations=strcat_array(make_set(OperationName, 5), ', '), Actions=strcat_array(make_set_if(Action, isnotempty(Action), 5), ', '), Said=take_anyif(substring(Said, 0, 200), Why == 'see Said') by Why, Kind, Identity, App, Address \
         | order by Times desc | take 20",
    )
}

impl Reader<'_> {
    pub(super) async fn refused_by(&self, id: &str, hours: i64, step: &str, span: (&str, &str)) -> Result<Found, String> {
        let is_storage = id.to_ascii_lowercase().contains("/storageaccounts/");
        let (own, ask) = (
            format!("{id}?api-version={}", if is_storage { STORAGE_API } else { VAULT_API }),
            json!({"target": id, "query": if is_storage { storage_query() } else { vault_query() }, "hours": hours}),
        );
        let (own, seen, counted, kept) = tokio::join!(
            self.get(&own),
            self.free_query(&ask),
            async {
                if is_storage { self.split(id, "Transactions", "Total", step, span, "ResponseType eq '*' and Authentication eq '*'").await } else { self.split(id, "ServiceApiResult", "Count", step, span, "StatusCode eq '403' and ActivityName eq '*'").await }
            },
            self.keeps_logs(id, is_storage)
        );
        let own = &own?["properties"];
        let mut found = Found { lines: if is_storage { storage_lines(own) } else { vault_lines(own) }, ..Found::default() };
        let counted = counted.unwrap_or_default();
        found.lines.extend(if is_storage { metric_lines(&counted) } else { vault_counts(&counted) });
        match seen {
            Ok(seen) => {
                let rows = self.with_names(seen.lines.into_iter().skip(1).collect()).await;
                if rows.is_empty() {
                    found.lines.push(String::from(if kept.is_none() { "refused requests in the logs: none in this period" } else { "refused requests in the logs: not known, see the notes" }));
                } else {
                    found.lines.push(String::from("refused requests, by reason and caller (times are UTC):"));
                    found.lines.extend(rows);
                    found.notes.push(String::from("an identity without a name is a person or an application that is no managed identity of an observed resource"));
                }
            }
            Err(why) => found.notes.push(format!("the logs were not read: {}", plain_error(&why, "").chars().take(200).collect::<String>())),
        }
        found.notes.extend(kept);
        Ok(found)
    }

    /// Says which part of the resource keeps no log of its requests. Without one the caller stays unknown.
    async fn keeps_logs(&self, id: &str, is_storage: bool) -> Option<String> {
        let places: Vec<(&str, String)> = if is_storage { TABLES.iter().map(|(part, _)| (*part, format!("{id}/{part}/default"))).collect() } else { vec![("vault", id.to_string())] };
        let lists = futures_util::future::join_all(places.iter().map(|(_, place)| {
            let path = format!("{place}/providers/Microsoft.Insights/diagnosticSettings?api-version={SETTINGS_API}");
            async move { self.get(&path).await }
        })).await;
        let without: Vec<&str> = places.iter().zip(&lists).filter(|(_, list)| list.as_ref().is_ok_and(|list| !sends_logs(list))).map(|((part, _), _)| part.trim_end_matches("Services")).collect();
        (!without.is_empty()).then(|| format!("no log of requests is kept for: {}. Who was refused there, and why, is only known after a diagnostic setting sends the logs to a Log Analytics workspace", without.join(", ")))
    }

    /// Writes the name of a managed identity beside its id.
    async fn with_names(&self, lines: Vec<String>) -> Vec<String> {
        if lines.is_empty() {
            return lines;
        }
        let known = self.fixed("resources | extend who = tolower(coalesce(tostring(properties.principalId), tostring(identity.principalId))) | where isnotempty(who) | project who, name").await.unwrap_or_default();
        named(lines, &known)
    }
}

fn named(lines: Vec<String>, known: &[Value]) -> Vec<String> {
    lines.into_iter().map(|line| {
        let low = line.to_ascii_lowercase();
        match known.iter().find(|row| row["who"].as_str().is_some_and(|who| who.len() > 8 && low.contains(who))) {
            Some(row) => format!("{line} (this identity belongs to {})", row["name"].as_str().unwrap_or("?")),
            None => line,
        }
    }).collect()
}

fn sends_logs(list: &Value) -> bool {
    list["value"].as_array().into_iter().flatten().any(|one| {
        let own = &one["properties"];
        own["workspaceId"].as_str().is_some_and(|id| !id.is_empty()) && own["logs"].as_array().into_iter().flatten().any(|log| log["enabled"] == true)
    })
}

fn vault_counts(parts: &[Part]) -> Vec<String> {
    parts.iter().filter_map(|part| {
        let n: f64 = part.points.iter().map(|p| p.1).sum();
        (n > 0.0).then(|| format!("counted: {} requests refused with 403 for {}", round(n), part.of.get("activityname").map_or("?", String::as_str)))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_say_which_reasons_are_possible() {
        let open = storage_lines(&json!({"networkAcls": {"defaultAction": "Allow"}, "allowSharedKeyAccess": false, "allowBlobPublicAccess": false}));
        assert!(open[0].contains("network is not the reason") && open[1].contains("keys and SAS tokens of them NOT allowed"), "{open:?}");
        let listed = door_lines(&json!({"publicNetworkAccess": "Enabled", "networkAcls": {"defaultAction": "Deny", "bypass": "AzureServices", "ipRules": [{"value": "192.0.2.1"}], "virtualNetworkRules": [{"id": "/subscriptions/x/subnets/snet-a"}]}}));
        assert!(listed[0].contains("addresses 192.0.2.1, subnets snet-a, trusted Azure services may enter"), "{listed:?}");
        let shut = vault_lines(&json!({"publicNetworkAccess": "Disabled", "enableRbacAuthorization": false, "accessPolicies": [{}, {}], "privateEndpointConnections": [{"properties": {"privateLinkServiceConnectionState": {"status": "Approved"}}}]}));
        assert!(shut[0].contains("OFF") && shut[0].ends_with("private endpoints: 1") && shut[1].contains("2 entries"), "{shut:?}");
    }

    #[test]
    fn counts_without_a_refusal_are_left_out() {
        let part = |kind: &str, way: &str, n: f64| Part { of: BTreeMap::from([(String::from("responsetype"), kind.to_string()), (String::from("authentication"), way.to_string())]), points: vec![(String::from("2026-12-28T01:00:00Z"), n)] };
        let lines = metric_lines(&[part("Success", "OAuth", 9.0), part("AuthorizationError", "OAuth", 3.0), part("AuthenticationError", "SAS", 5.0), part("AuthorizationError", "OAuth", 1.0), part("NetworkError", "", 0.0)]);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("5 requests with SAS") && lines[1].contains("4 requests with OAuth"), "{lines:?}");
    }

    #[test]
    fn a_log_that_goes_nowhere_keeps_nothing() {
        let setting = |workspace: &str, on: bool| json!({"value": [{"properties": {"workspaceId": workspace, "logs": [{"enabled": on}]}}]});
        assert!(sends_logs(&setting("/w", true)));
        assert!(!sends_logs(&setting("/w", false)) && !sends_logs(&setting("", true)) && !sends_logs(&json!({"value": []})));
    }

    #[test]
    fn a_managed_identity_is_named() {
        let lines = named(vec![String::from("Identity: AAAA-BBBB-1"), String::from("Identity: other")], &[json!({"who": "aaaa-bbbb-1", "name": "app-a"}), json!({"who": "", "name": "none"})]);
        assert!(lines[0].ends_with("belongs to app-a)") && lines[1] == "Identity: other", "{lines:?}");
    }
}
