// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Whether a change would be possible, before anybody asks for it: `POST /internal/change/judge`.
//!
//! Core reads the locks and asks Azure Policy with its own reader identity. What the executor may do is
//! asked from the executor, because only that identity changes a resource. Nothing here changes one. A
//! check that could not be read is named and never counts as passed.

use super::*;
use fdai_agents::change::{self, requestable};
use fdai_agents::permission::{self, Check};
use fdai_agents::app_version;
use fdai_agents::revision::{self, ROLLBACK};
use fdai_agents::waf_gateway::DEPLOY;
use fdai_agents::workload;
use fdai_agents::promotion::{stopped, KILL_SWITCH_KEY, MODE_KEY_PREFIX, RUNTIME_POLICY_KEY};
use fdai_contracts::arm_scope::arm_scope;
use fdai_http_runtime::axum::{extract::State, http::HeaderMap, http::StatusCode, response::Response, Json};
use fdai_http_runtime::json_no_store;

const DEADLINE: Duration = Duration::from_secs(20);
const MAX_TARGETS: usize = 3;
const MAX_NAMES: usize = 6;
const AUTHORIZATION: &str = "providers/Microsoft.Authorization";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, crate = "fdai_http_runtime::serde")]
pub(super) struct Asked {
    /// Resources, or resource groups, by name or by inventory id.
    names: Vec<String>,
    groups: Vec<String>,
    /// `create`, `delete`, `change`, an action type, or empty when the question names no change.
    act: String,
    /// The Azure type to create, such as `Microsoft.Network/applicationGateways`.
    #[serde(rename = "type")]
    kind: String,
    location: String,
    /// An app inside a cluster, as `namespace/name` or only its name. The names then say which cluster.
    app: String,
    /// How many copies of the app are wanted, or 0 when nobody named a number.
    count: i64,
}

/// `Provider.Name/type`, also with types below it.
fn is_azure_type(kind: &str) -> bool {
    let mut parts = kind.split('/');
    let plain = |part: &str| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric());
    let provider = parts.next().unwrap_or("");
    let rest: Vec<&str> = parts.collect();
    kind.len() <= 160
        && provider.split('.').count() >= 2
        && provider.split('.').all(plain)
        && (1..=4).contains(&rest.len())
        && rest.into_iter().all(plain)
}

impl Asked {
    fn is_valid(&self) -> bool {
        let name = |text: &String| (1..=400).contains(&text.len()) && !text.chars().any(char::is_control);
        let word = |text: &str| text.len() <= 80 && text.chars().all(|c| c.is_ascii_alphanumeric() || " .-_".contains(c));
        self.names.len() <= MAX_NAMES
            && self.groups.len() <= MAX_NAMES
            && self.names.iter().chain(&self.groups).all(name)
            && word(&self.act)
            && word(&self.location)
            && (0..=workload::MOST_REPLICAS).contains(&self.count)
            && (self.app.is_empty() || self.app_path().is_some())
            && (self.kind.is_empty() || is_azure_type(&self.kind))
    }

    /// Where a cluster lists the app, by its namespace or by its name in all of them.
    fn app_path(&self) -> Option<String> {
        let (space, name) = self.app.split_once('/').unwrap_or(("", &self.app));
        // The same check that an id of an app has to pass.
        let any = "scope-0/resource-group/x/providers/microsoft.containerservice/managedclusters/x";
        workload::id_of(any, if space.is_empty() { "x" } else { space }, name)?;
        let within = if space.is_empty() { String::new() } else { format!("/namespaces/{space}") };
        Some(format!("/apis/apps/v1{within}/deployments?fieldSelector=metadata.name%3D{name}&limit=20"))
    }

    /// What is asked for a thing that the inventory does not hold can be meant for an app in a cluster.
    fn as_app(&self) -> Option<Self> {
        let act = match self.act.as_str() {
            "ops.restart-service" | "ops.scale-out" | "ops.scale-in" | app_version::ROLLBACK => self.act.clone(),
            // The same wish, for an app that turned out to run in a cluster.
            ROLLBACK => String::from(app_version::ROLLBACK),
            _ => return None,
        };
        let app = self.names.first()?.to_ascii_lowercase();
        let asked = Self { app, act, names: Vec::new(), ..self.clone() };
        asked.is_valid().then_some(asked)
    }

    /// Whether the name of an app that no cluster has can mean this resource.
    fn fits(&self, place: &Place) -> bool {
        change::azure_type(&place.id) == CONTAINER_APP || (self.act.contains('.') && self.needs(place).1)
    }

    /// The same wish for an Azure resource of this name. An app with a namespace is always in a cluster.
    fn as_resource(&self) -> Option<Self> {
        if self.app.is_empty() || self.app.contains('/') {
            return None;
        }
        let act = if self.act == app_version::ROLLBACK { ROLLBACK } else { self.act.as_str() };
        Some(Self { names: vec![self.app.clone()], act: String::from(act), app: String::new(), ..self.clone() })
    }

    /// The same change with the direction that leads from the copies of the app to the wanted number.
    fn towards_count(&self, found: &[Value]) -> Self {
        let mut asked = self.clone();
        if let ([app], true) = (found, self.count > 0 && self.act.starts_with("ops.scale-")) {
            match app["replicas"].as_i64().map(|now| self.count.cmp(&now)) {
                Some(std::cmp::Ordering::Greater) => asked.act = String::from("ops.scale-out"),
                Some(std::cmp::Ordering::Less) => asked.act = String::from("ops.scale-in"),
                _ => {}
            }
        }
        asked
    }

    fn creates(&self) -> bool {
        self.act == "create"
    }

    /// The Azure operations of the wanted change. The second value says whether FDAI has a way to do it.
    fn needs(&self, target: &Place) -> (Vec<String>, bool) {
        let kind = change::azure_type(&target.id);
        match self.act.as_str() {
            "" => (Vec::new(), !requestable(&target.id).is_empty()),
            "create" if self.kind.is_empty() => (Vec::new(), false),
            "create" => (vec![format!("{}/write", self.kind)], false),
            "delete" if kind.is_empty() => {
                (vec![String::from("Microsoft.Resources/subscriptions/resourceGroups/delete")], false)
            }
            "delete" => (vec![format!("{kind}/delete")], false),
            "change" if kind.is_empty() => {
                (vec![String::from("Microsoft.Resources/subscriptions/resourceGroups/write")], false)
            }
            "change" => (vec![format!("{kind}/write")], !requestable(&target.id).is_empty()),
            action => match change::plan(action, &target.id, &change::example_parameters(action, &target.id)) {
                Ok(Some(change)) => (permission::operations(&change, &target.id), true),
                // The change fits the resource but needs a value that nobody named yet.
                Err(_) => (vec![format!("{kind}/write")], true),
                Ok(None) => (Vec::new(), false),
            },
        }
    }
}

/// Where the change would happen.
#[derive(Clone, Debug)]
struct Place {
    id: String,
    path: String,
    subscription: String,
    location: String,
}

fn sql_list(items: impl Iterator<Item = String>) -> String {
    let list: Vec<String> = items.map(|item| pg_quote_literal(&item.to_ascii_lowercase())).collect();
    if list.is_empty() { String::from("NULL") } else { list.join(", ") }
}

fn places_sql(asked: &Asked) -> String {
    let last = |name: &String| name.rsplit('/').next().unwrap_or("").to_string();
    let ids = sql_list(asked.names.iter().chain(&asked.groups).cloned());
    let names = sql_list(asked.names.iter().map(last));
    let groups = sql_list(asked.groups.iter().map(last));
    // A named resource says where, so a group that is named beside it only narrows the choice.
    let narrowed = if asked.names.is_empty() || asked.groups.is_empty() {
        String::new()
    } else {
        format!(" AND lower(split_part(id, '/', 3)) IN ({groups})")
    };
    let wanted = if asked.names.is_empty() {
        format!("lower(id) IN ({ids}) OR (properties->>'type' = 'resource-group' AND lower(properties->>'name') IN ({groups}))")
    } else {
        format!("lower(id) IN ({ids}) OR (lower(properties->>'name') IN ({names}){narrowed})")
    };
    format!(
        "SELECT id, properties->'properties'->>'subscriptionId', \
                COALESCE(properties->'properties'->>'location', properties->>'location', '') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' AND split_part(id, '/', 2) = 'resource-group' \
           AND properties->>'type' NOT LIKE 'authorization.%' AND ({wanted}) \
         ORDER BY id LIMIT {}",
        MAX_TARGETS + 1
    )
}

fn place_of(row: &[Option<String>], creates: bool) -> Option<Place> {
    let cell = |i: usize| row.get(i).cloned().flatten().unwrap_or_default();
    // A new resource stands beside the named one, in its resource group.
    let id = if creates { cell(0).split('/').take(3).collect::<Vec<_>>().join("/") } else { cell(0) };
    let path = arm_scope(&id, &cell(1))?;
    Some(Place { path, subscription: cell(1).to_ascii_lowercase(), location: cell(2), id })
}

/// Reads lists of Azure for this question.
struct Reader<'a> {
    base: &'a str,
    token: &'a str,
}

impl Reader<'_> {
    async fn list(&self, path: &str) -> Option<Vec<Value>> {
        let answer = send_arm_json(Method::GET, &format!("{}{path}", self.base), self.token, None).await.ok()?;
        // A list with more pages is not the whole list.
        if answer["nextLink"].as_str().is_some_and(|next| !next.is_empty()) {
            return None;
        }
        answer["value"].as_array().cloned()
    }

    /// Every lock of the subscription, because a lock above the target holds for it as well.
    async fn locks(&self, place: &Place, needs: &[String]) -> (Check, Value) {
        let path = format!("/subscriptions/{}/{AUTHORIZATION}/locks?api-version=2020-05-01", place.subscription);
        let Some(all) = self.list(&path).await else {
            return (Check::Unread, Value::Null);
        };
        let deletes = needs.iter().any(|op| op.to_ascii_lowercase().ends_with("/delete"));
        let found: Vec<Value> = all.iter().filter_map(|lock| lock_on(lock, place, needs, deletes)).collect();
        let stops = found.iter().any(|lock| lock["stops"] == true);
        (if stops { Check::Stops } else { Check::Passes }, json!(found))
    }

    /// The revisions of a container app, which no record holds.
    async fn revisions(&self, place: &Place) -> Value {
        const API: &str = "api-version=2024-03-01";
        let app = format!("{}{}?{API}", self.base, place.path);
        let path = format!("{}/revisions?{API}", place.path);
        let (app, all) = tokio::join!(send_arm_json(Method::GET, &app, self.token, None), self.list(&path));
        match (app, all) {
            (Ok(app), Some(all)) => revision::overview(&app, &all),
            _ => Value::Null,
        }
    }

    /// The versions of an app that its cluster keeps.
    async fn app_versions(&self, place: &Place) -> Value {
        let Some(app) = workload::Workload::of(&place.path) else {
            return Value::Null;
        };
        let read = |path: String| async move {
            super::azure_reads::cluster::read_object(self.base, self.token, app.cluster, &path).await.ok()
        };
        let Some(shown) = read(app.path()).await else {
            return Value::Null;
        };
        let all = read(app_version::list_path(app.namespace, &shown)).await;
        all.and_then(|all| all["items"].as_array().cloned()).map_or(Value::Null, |all| app_version::overview(&shown, &all))
    }

    /// Whether Azure offers the type in this region, with the newest version of its interface.
    async fn offer(&self, place: &Place, kind: &str, location: &str) -> (Check, Value) {
        let (provider, name) = kind.split_once('/').unwrap_or((kind, ""));
        let url = format!("{}/subscriptions/{}/providers/{provider}?api-version=2021-04-01", self.base, place.subscription);
        match send_arm_json(Method::GET, &url, self.token, None).await {
            Ok(answer) => offer_of(&answer, name, location),
            Err(_) => (Check::Unread, Value::Null),
        }
    }

    /// Azure Policy evaluates a resource that does not exist yet. The request changes nothing.
    async fn policy(&self, place: &Place, kind: &str, location: &str, version: &str) -> (Check, Value) {
        let url = format!(
            "{}{}/providers/Microsoft.PolicyInsights/checkPolicyRestrictions?api-version=2023-03-01",
            self.base, place.path
        );
        let body = json!({
            "resourceDetails": {
                "resourceContent": {"type": kind, "name": "fdai-check", "location": location},
                "apiVersion": version,
            },
            "includeAuditEffect": false,
        });
        match send_arm_json(Method::POST, &url, self.token, Some(body)).await {
            Ok(answer) => policy_of(&answer),
            Err(_) => (Check::Unread, Value::Null),
        }
    }
}

/// A lock that holds for the target, and whether it stops the change.
fn lock_on(lock: &Value, place: &Place, needs: &[String], deletes: bool) -> Option<Value> {
    let at = permission::lock_place(lock["id"].as_str()?)?;
    let level = lock["properties"]["level"].as_str().unwrap_or("");
    permission::lock_reaches(&at, &place.path, deletes).then(|| {
        json!({
            "name": lock["name"], "level": level, "note": lock["properties"]["notes"],
            "on": at.rsplit('/').next(),
            "stops": needs.iter().any(|op| permission::lock_stops(level, op)),
        })
    })
}

fn offer_of(answer: &Value, name: &str, location: &str) -> (Check, Value) {
    let Some(types) = answer["resourceTypes"].as_array() else {
        return (Check::Unread, Value::Null);
    };
    let Some(known) = types.iter().find(|t| t["resourceType"].as_str().is_some_and(|t| t.eq_ignore_ascii_case(name))) else {
        return (Check::Stops, json!({"type_known": false}));
    };
    let versions: Vec<&str> = known["apiVersions"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let version = versions.iter().find(|v| !v.contains("preview")).or(versions.first()).copied().unwrap_or("");
    let plain = |text: &str| text.replace(' ', "").to_ascii_lowercase();
    let regions: Vec<String> = known["locations"].as_array().into_iter().flatten().filter_map(Value::as_str).map(plain).collect();
    // A type without regions is global.
    let offered = location.is_empty() || regions.is_empty() || regions.contains(&plain(location));
    let registered = answer["registrationState"].as_str().is_some_and(|state| state.eq_ignore_ascii_case("Registered"));
    let check = if offered && registered { Check::Passes } else { Check::Stops };
    (check, json!({"type_known": true, "registered": registered, "in_region": offered, "location": location, "api_version": version}))
}

fn policy_of(answer: &Value) -> (Check, Value) {
    let Some(evaluations) = answer["contentEvaluationResult"]["policyEvaluations"].as_array() else {
        return (Check::Unread, Value::Null);
    };
    let text = |value: &Value| value.as_str().unwrap_or("").chars().take(300).collect::<String>();
    let refusals: Vec<Value> = evaluations
        .iter()
        .filter(|e| e["evaluationResult"] == "NonCompliant")
        .filter(|e| e["effectDetails"]["policyEffect"].as_str().is_some_and(|effect| effect.eq_ignore_ascii_case("deny")))
        .take(8)
        .map(|e| json!({"policy": text(&e["policyInfo"]["policyAssignmentName"]), "reason": text(&e["evaluationDetails"]["reason"])}))
        .collect();
    let mut conditions: Vec<Value> = Vec::new();
    for field in answer["fieldRestrictions"].as_array().into_iter().flatten() {
        for rule in field["restrictions"].as_array().into_iter().flatten().take(4) {
            let assignment = text(&rule["policy"]["policyAssignmentId"]);
            conditions.push(json!({
                "field": field["field"], "result": rule["result"], "effect": rule["policyEffect"],
                "values": rule["values"], "policy": assignment.rsplit('/').next(), "reason": text(&rule["reason"]),
            }));
        }
    }
    conditions.truncate(12);
    let check = if refusals.is_empty() { Check::Passes } else { Check::Stops };
    (check, json!({"refusals": refusals, "conditions": conditions}))
}

/// What the executor may do at the place, from its own answer.
fn executor_of(answer: &Result<(u16, Value), String>, needs: &[String]) -> (Check, Value) {
    let body = match answer {
        Ok((200, body)) if body["permissions"].is_array() => body,
        Ok((_, body)) => return (Check::Unread, json!({"read": false, "reason": body["message"].as_str().or(body["error"].as_str())})),
        Err(_) => return (Check::Unread, json!({"read": false, "reason": "executor_not_reachable"})),
    };
    let roles = body["permissions"].as_array().map(Vec::as_slice).unwrap_or_default();
    let missing = permission::missing(roles, needs);
    let principal = body["principal_id"].as_str().unwrap_or("");
    // Without the list of deny assignments, nobody knows whether one holds.
    let denied = body["deny_assignments"].as_array().map(|all| {
        all.iter().map(|one| (permission::denied(one, principal, needs), &one["properties"]["denyAssignmentName"])).collect::<Vec<_>>()
    });
    let refused: Vec<&Value> = denied.iter().flatten().filter(|(hit, _)| *hit == Some(true)).map(|(_, name)| *name).collect();
    let unsure = denied.as_ref().is_none_or(|all| all.iter().any(|(hit, _)| hit.is_none()));
    let check = if !missing.is_empty() || !refused.is_empty() {
        Check::Stops
    } else if unsure {
        Check::Unread
    } else {
        Check::Passes
    };
    (check, json!({
        "read": true, "principal_id": body["principal_id"], "has_any_role": !roles.is_empty(),
        "missing": missing, "denied_by": refused, "deny_rules_unsure": unsure,
    }))
}

fn executor_is_connected() -> bool {
    std::env::var("FDAI_EXECUTOR_URL").is_ok_and(|url| !url.trim().is_empty())
}

/// Whether the wanted action may already change something, or only records what it would do. Empty when
/// FDAI has no action for it.
fn mode_for(asked: &Asked, place: &Place, settings: &Value) -> Option<&'static str> {
    let actions = settings["actions"].as_array()?;
    let possible = requestable(&place.id);
    let wanted = |name: &str| if asked.act == "change" { possible.contains(&name) } else { asked.act == name };
    let enforced = actions.iter().any(|a| a["mode"] == "enforce" && a["action"].as_str().is_some_and(wanted));
    Some(if enforced { "enforce" } else { "shadow" })
}

async fn judge_place(reader: Result<&Reader<'_>, ()>, asked: &Asked, place: &Place, settings: &Value) -> Value {
    let (needs, has_action) = asked.needs(place);
    // Azure Policy judges what is written or deleted. An operation such as a start is not its matter.
    let policy_matters = needs.iter().any(|op| op.ends_with("/write") || op.ends_with("/delete"));
    let location = if asked.location.is_empty() { &place.location } else { &asked.location };
    let wants_policy = asked.creates() && !asked.kind.is_empty();
    // A gateway needs rights in the whole resource group of the network, not only on the network.
    let group = || place.id.split('/').take(3).collect::<Vec<_>>().join("/");
    let body = json!({"logical_target": if asked.act == DEPLOY { group() } else { place.id.clone() }});
    let executor = async {
        if !executor_is_connected() {
            return (Check::Stops, json!({"connected": false}));
        }
        let answer = crate::alert_hil_thor_bridge::post_thor_json("/internal/executor/permissions", &body).await;
        let (check, mut found) = executor_of(&answer, &needs);
        found["connected"] = json!(true);
        (check, found)
    };
    let locks = async {
        match reader {
            Ok(reader) => reader.locks(place, &needs).await,
            Err(()) => (Check::Unread, Value::Null),
        }
    };
    let policy = async {
        match reader {
            _ if !wants_policy => {
                let policy = if policy_matters { Check::Unread } else { Check::Passes };
                ((Check::Passes, Value::Null), (policy, Value::Null))
            }
            Ok(reader) => {
                let offer = reader.offer(place, &asked.kind, location).await;
                let version = offer.1["api_version"].as_str().unwrap_or("").to_string();
                let policy = if version.is_empty() {
                    (Check::Unread, Value::Null)
                } else {
                    reader.policy(place, &asked.kind, location, &version).await
                };
                (offer, policy)
            }
            Err(()) => ((Check::Unread, Value::Null), (Check::Unread, Value::Null)),
        }
    };
    let revisions = async {
        match reader {
            Ok(reader) if asked.act == ROLLBACK && has_action => reader.revisions(place).await,
            Ok(reader) if asked.act == app_version::ROLLBACK && has_action => reader.app_versions(place).await,
            _ => Value::Null,
        }
    };
    let ((executor_check, executor), (lock_check, locks), ((offer_check, offer), (policy_check, policy)), revisions) =
        tokio::join!(executor, locks, policy, revisions);
    let azure = [executor_check, lock_check, offer_check, policy_check];
    let mode = if has_action && !asked.act.is_empty() { mode_for(asked, place, settings) } else { None };
    let ready = has_action && mode == Some("enforce") && settings["stopped"].is_null();
    let fdai = if ready { Check::Passes } else { Check::Stops };
    // Without a named change there is nothing to give a verdict on, only what holds at the place.
    let verdict = if asked.act.is_empty() {
        "no_change_named"
    } else {
        permission::verdict(&[&azure[..], &[fdai]].concat())
    };
    // One change can need several roles. The right that is missing tells which one is asked for.
    let lacking = executor["missing"][0].as_str().map(String::from);
    json!({
        "target": place.id, "location": location, "operations": needs, "verdict": verdict,
        "fdai_has_action": has_action, "action_mode": mode, "stopped": settings["stopped"],
        "possible_actions": requestable(&place.id),
        // Told also when the rights could not be read, because the operation alone decides it.
        "usual_role": lacking.or(needs.last().cloned()).map(|op| permission::usual_role(&op)).or(asked.creates().then_some("Contributor")),
        "executor": executor, "locks": locks, "offer": offer, "policy": policy, "revisions": revisions,
        "policy_checked": wants_policy && policy_check != Check::Unread, "policy_wanted": wants_policy,
    })
}

/// The switches of FDAI itself, and whether each action may already change something.
fn settings_of(rows: &[Vec<Option<String>>]) -> Value {
    let read = |key: &str| {
        rows.iter()
            .find(|row| row.first().cloned().flatten().as_deref() == Some(key))
            .and_then(|row| row.get(1).cloned().flatten())
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
    };
    let actions: Vec<Value> = change::EXECUTABLE_ACTIONS
        .iter()
        .map(|action| {
            let mode = read(&format!("{MODE_KEY_PREFIX}{action}"));
            let changes = mode.is_some_and(|mode| mode["mode"] == "enforce");
            json!({"action": action, "mode": if changes { "enforce" } else { "shadow" }})
        })
        .collect();
    json!({
        "stopped": stopped(read(KILL_SWITCH_KEY).as_ref(), read(RUNTIME_POLICY_KEY).as_ref()),
        "actions": actions, "executor_connected": executor_is_connected(),
    })
}

/// Puts the apps with the asked name in the place of their clusters. The inventory does not hold them, so
/// each cluster is asked. Without a named cluster, every cluster of the inventory is.
async fn find_apps(
    state: &AzureInventoryObserverState,
    asked: &Asked,
    cfg: &PgConnectionConfig,
    places: &mut Vec<Place>,
) -> Value {
    let is_cluster = |place: &Place| change::azure_type(&place.id) == "microsoft.containerservice/managedclusters";
    places.retain(is_cluster);
    let named = !places.is_empty();
    if !named {
        let rows = PgWireClient::query_many_readonly_pooled(cfg, &[CLUSTERS]).await;
        let rows = rows.ok().and_then(|all| all.into_iter().next()).map(|found| found.rows).unwrap_or_default();
        places.extend(rows.iter().filter_map(|row| place_of(row, false)).filter(is_cluster));
    }
    let path = asked.app_path().unwrap_or_default();
    let token = state.acquire_cached_arm_token(false).await;
    let base = state.config.arm_base_url.trim_end_matches('/');
    let looks = places.iter().map(|cluster| {
        let (token, path) = (&token, &path);
        async move {
            let token = token.as_ref().map_err(|_| String::from("Azure could not be asked"))?;
            super::azure_reads::cluster::read_object(base, token, &cluster.path, path).await
        }
    });
    let answers = futures_util::future::join_all(looks).await;
    let (found, apps, clusters) = apps_of(places, &answers);
    *places = found;
    json!({"asked": asked.app, "cluster_was_named": named, "found": apps, "clusters": clusters})
}

const CONTAINER_APP: &str = "microsoft.app/containerapps";
const CLUSTERS: &str = "SELECT id, properties->'properties'->>'subscriptionId', \
        COALESCE(properties->'properties'->>'location', properties->>'location', '') \
     FROM ontology_resource WHERE object_type = 'Resource' \
       AND id LIKE '%/providers/microsoft.containerservice/managedclusters/%' ORDER BY id LIMIT 12";

/// The apps that the clusters listed, and what each cluster answered.
fn apps_of(clusters: &[Place], answers: &[Result<Value, String>]) -> (Vec<Place>, Vec<Value>, Vec<Value>) {
    let (mut found, mut apps) = (Vec::new(), Vec::new());
    let mut told = Vec::new();
    for (cluster, answer) in clusters.iter().zip(answers) {
        let before = found.len();
        for app in answer.iter().flat_map(|list| list["items"].as_array().into_iter().flatten()) {
            let part = |name: &str| app["metadata"][name].as_str().unwrap_or("");
            let id = |cluster: &str| workload::id_of(cluster, part("namespace"), part("name"));
            if let Some(id) = id(&cluster.id) {
                let below = id[cluster.id.len()..].to_string();
                apps.push(json!({"target": id, "replicas": app["spec"]["replicas"]}));
                found.push(Place { id, path: format!("{}{below}", cluster.path), ..cluster.clone() });
            }
        }
        told.push(json!({"cluster": cluster.id, "found": found.len() - before, "problem": answer.as_ref().err()}));
    }
    (found, apps, told)
}

async fn read_places(cfg: &PgConnectionConfig, sql: &str) -> Vec<Place> {
    let read = PgWireClient::query_many_readonly_pooled(cfg, &[sql]).await;
    let found = read.ok().and_then(|all| all.into_iter().next());
    found.iter().flat_map(|found| &found.rows).filter_map(|row| place_of(row, false)).collect()
}

/// What the inventory holds below these places.
fn parts_sql(places: &[Place]) -> String {
    let below: Vec<String> =
        places.iter().map(|place| format!("starts_with(lower(id), {})", pg_quote_literal(&format!("{}/", place.id.to_ascii_lowercase())))).collect();
    format!(
        "SELECT id, properties->'properties'->>'subscriptionId', \
                COALESCE(properties->'properties'->>'location', properties->>'location', '') \
         FROM ontology_resource \
         WHERE object_type = 'Resource' AND properties->>'type' NOT LIKE 'authorization.%' \
           AND split_part(id, '/', 4) = 'providers' AND ({}) ORDER BY id LIMIT 40",
        below.join(" OR ")
    )
}

async fn judge(state: &AzureInventoryObserverState, asked: &Asked) -> Result<Value, (StatusCode, &'static str)> {
    if !asked.is_valid() {
        return Err((StatusCode::BAD_REQUEST, "invalid_judgment_request"));
    }
    let unavailable = (StatusCode::SERVICE_UNAVAILABLE, "store_unavailable");
    let cfg = state.config.database_url.as_deref().and_then(|dsn| PgConnectionConfig::from_dsn(dsn).ok()).ok_or(unavailable)?;
    let settings = format!(
        "SELECT key, value::text FROM state_kv WHERE key IN ('{KILL_SWITCH_KEY}', '{RUNTIME_POLICY_KEY}') \
         OR starts_with(key, '{MODE_KEY_PREFIX}')"
    );
    let places = places_sql(asked);
    let read = PgWireClient::query_many_readonly_pooled(&cfg, &[&places, &settings]).await.map_err(|_| unavailable)?;
    let (Some(found), Some(settings)) = (read.first(), read.get(1)) else {
        return Err(unavailable);
    };
    let mut places: Vec<Place> = Vec::new();
    for place in found.rows.iter().filter_map(|row| place_of(row, asked.creates())) {
        if !places.iter().any(|known| known.id == place.id) {
            places.push(place);
        }
    }
    let as_app = if places.is_empty() && asked.app.is_empty() { asked.as_app() } else { None };
    let asked = as_app.as_ref().unwrap_or(asked);
    let mut apps = if asked.app.is_empty() { Value::Null } else { find_apps(state, asked, &cfg, &mut places).await };
    // No cluster has the app, but an Azure resource can have this name, such as a container app or a machine.
    let outside = if apps.is_null() || !places.is_empty() { None } else { asked.as_resource() };
    if let Some(app) = &outside {
        places = read_places(&cfg, &places_sql(app)).await;
        places.retain(|place| app.fits(place));
        if !places.is_empty() {
            apps = Value::Null;
        }
    }
    let asked = outside.as_ref().filter(|_| apps.is_null()).unwrap_or(asked);
    let asked_act = asked.act.contains('.') && !places.is_empty();
    if asked_act && !places.iter().any(|place| asked.needs(place).1) {
        // The setting can belong to a part with its own record, such as a database of the named server.
        let mut parts = read_places(&cfg, &parts_sql(&places)).await;
        parts.retain(|part| asked.needs(part).1);
        if !parts.is_empty() {
            places = parts;
        }
    }
    let asked = &asked.towards_count(apps["found"].as_array().map(Vec::as_slice).unwrap_or_default());
    let more = places.len() > MAX_TARGETS;
    places.truncate(MAX_TARGETS);
    let settings = settings_of(&settings.rows);
    let token = state.acquire_cached_arm_token(false).await;
    let reader = token.as_ref().ok().map(|token| Reader { base: state.config.arm_base_url.trim_end_matches('/'), token });
    let judged = futures_util::future::join_all(
        places.iter().map(|place| judge_place(reader.as_ref().ok_or(()), asked, place, &settings)),
    )
    .await;
    Ok(json!({
        "targets": judged, "more_targets": more, "fdai": settings, "apps": apps, "act": asked.act,
        "checked_at": format_utc_rfc3339_now(), "execution_authority": false,
    }))
}

pub(super) async fn handle_judge(
    State(state): State<AzureInventoryObserverState>,
    headers: HeaderMap,
    Json(asked): Json<Asked>,
) -> Response {
    if let Err(refused) = crate::effect_observation_gateway::require_internal_reader(&headers).await {
        return refused;
    }
    let answer = tokio::time::timeout(DEADLINE, judge(&state, &asked)).await;
    match answer.unwrap_or(Err((StatusCode::GATEWAY_TIMEOUT, "judgment_timeout"))) {
        Ok(judged) => json_no_store(StatusCode::OK, judged),
        Err((status, code)) => json_no_store(status, json!({"error": code, "execution_authority": false})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VM: &str = "scope-0/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-a";

    fn place(id: &str) -> Place {
        let path = format!("/subscriptions/s/resourceGroups/{}", id.split_once("/resource-group/").map_or("", |(_, p)| p));
        Place { id: id.to_string(), path, subscription: String::from("s"), location: String::from("koreacentral") }
    }

    fn asked(act: &str, kind: &str) -> Asked {
        Asked { act: act.to_string(), kind: kind.to_string(), ..Asked::default() }
    }

    #[test]
    fn only_plain_names_and_types_are_read() {
        assert!(is_azure_type("Microsoft.Network/applicationGateways") && is_azure_type("Microsoft.Sql/servers/databases"));
        for bad in ["applicationGateways", "Microsoft.Network", "Microsoft.Network/", "Microsoft.Network/../x", "a.b/c?d"] {
            assert!(!is_azure_type(bad), "{bad}");
        }
        assert!(!Asked { act: String::from("create' OR 1=1"), ..Asked::default() }.is_valid());
        let sql = places_sql(&Asked { names: vec![String::from("x' OR '1'='1")], ..Asked::default() });
        assert!(sql.contains("'x'' or ''1''=''1'"), "{sql}");
    }

    #[test]
    fn an_app_that_no_cluster_has_can_be_one_of_container_apps() {
        let in_cluster = Asked { app: String::from("web"), act: String::from(app_version::ROLLBACK), ..Asked::default() };
        let outside = in_cluster.as_resource().expect("the same name");
        assert_eq!((outside.names.as_slice(), outside.app.as_str(), outside.act.as_str()), (&[String::from("web")][..], "", ROLLBACK));
        // People also say "restart vm-a", and the plan can take the machine for an app.
        let restart = Asked { act: String::from("ops.restart-service"), ..in_cluster.clone() }.as_resource().expect("the same name");
        assert!(restart.fits(&place(VM)) && !outside.fits(&place(VM)));
        assert!(Asked { app: String::from("shop/web"), ..in_cluster }.as_resource().is_none());
    }

    #[test]
    fn a_setting_of_a_database_is_looked_for_below_the_named_server() {
        let server = place("scope-0/resource-group/rg/providers/microsoft.sql/servers/s'1");
        let database = place("scope-0/resource-group/rg/providers/microsoft.sql/servers/s1/databases/db");
        assert!(!asked("remediate.enable-tde", "").needs(&server).1 && asked("remediate.enable-tde", "").needs(&database).1);
        let sql = parts_sql(&[server]);
        assert!(sql.contains("microsoft.sql/servers/s''1/')"), "{sql}");
    }

    #[test]
    fn creating_and_deleting_need_a_right_that_fdai_has_no_action_for() {
        let vm = place(VM);
        assert_eq!(asked("create", "Microsoft.Network/applicationGateways").needs(&vm),
            (vec![String::from("Microsoft.Network/applicationGateways/write")], false));
        assert_eq!(asked("delete", "").needs(&vm), (vec![String::from("microsoft.compute/virtualmachines/delete")], false));
        assert!(asked("ops.start-vm", "").needs(&vm).1);
        assert_eq!(asked("ops.restart-service", "").needs(&vm),
            (["read", "restart/action"].map(|right| format!("microsoft.compute/virtualmachines/{right}")).to_vec(), true));
        assert_eq!(asked("remediate.enable-rbac", "").needs(&vm), (Vec::new(), false));
        let app = place("scope-0/resource-group/rg/providers/microsoft.app/containerapps/web");
        let (needs, possible) = asked(ROLLBACK, "").needs(&app);
        assert!(possible && needs.last().is_some_and(|op| op == "microsoft.app/containerapps/write"), "{needs:?}");
        assert!(!asked(ROLLBACK, "").needs(&vm).1);
        let row = [Some(String::from(VM)), None, None];
        assert!(place_of(&row, true).is_none(), "a place without its subscription is no place");
    }

    #[test]
    fn an_app_is_found_in_its_cluster_and_judged_with_its_own_rights() {
        let cluster = place("scope-0/resource-group/rg/providers/microsoft.containerservice/managedclusters/aks");
        let list = json!({"items": [{"metadata": {"namespace": "shop", "name": "web"}, "spec": {"replicas": 3}}, {"metadata": {"namespace": "kube-system", "name": "web"}}]});
        let (found, apps, told) = apps_of(&[cluster.clone(), cluster.clone()], &[Ok(list), Err(String::from("closed"))]);
        assert_eq!(found.len(), 2);
        assert_eq!((&told[0]["found"], &told[1]["problem"]), (&json!(2), &json!("closed")));
        assert!(found[0].path.ends_with("/managedclusters/aks/namespaces/shop/deployments/web"), "{}", found[0].path);
        assert_eq!(change::azure_type(&found[0].id), workload::DEPLOYMENT);

        let (needs, possible) = asked("ops.restart-service", "").needs(&found[0]);
        assert!(possible && needs.last().is_some_and(|op| op.ends_with("/apps/deployments/write")), "{needs:?}");
        assert!(!asked("ops.restart-service", "").needs(&found[1]).1, "the cluster itself stays as it is");
        // Every right over the cluster says nothing about the apps in it.
        let answer = |role: Value| Ok((200, json!({"principal_id": "me", "permissions": [role], "deny_assignments": []})));
        assert_eq!(executor_of(&answer(json!({"actions": ["*"]})), &needs).0, Check::Stops);
        assert_eq!(executor_of(&answer(json!({"actions": ["*"], "dataActions": ["Microsoft.ContainerService/managedClusters/apps/deployments/*"]})), &needs).0, Check::Passes);

        let scale = |count: i64| Asked { act: String::from("ops.scale-out"), count, ..Asked::default() }.towards_count(&apps[..1]).act;
        assert_eq!((scale(5).as_str(), scale(1).as_str(), scale(3).as_str(), scale(0).as_str()),
            ("ops.scale-out", "ops.scale-in", "ops.scale-out", "ops.scale-out"));
        let unknown = Asked { names: vec![String::from("Web")], act: String::from("ops.restart-service"), ..Asked::default() };
        assert_eq!(unknown.as_app().expect("app").app, "web");
        let back = Asked { act: String::from(ROLLBACK), ..unknown.clone() }.as_app().expect("app");
        assert_eq!(back.act, app_version::ROLLBACK);
        let (needs, possible) = back.needs(&found[0]);
        assert!(possible && needs.iter().any(|op| op.ends_with("/apps/replicasets/read")), "{needs:?}");
        assert!(Asked { act: String::from("ops.start-vm"), ..unknown }.as_app().is_none(), "no app has a power switch");

        let named = |app: &str| Asked { app: String::from(app), ..Asked::default() };
        assert!(named("shop/web").is_valid() && named("web").is_valid());
        for bad in ["shop/web/x", "a b", "web&x=1", "/", "shop/"] {
            assert!(!named(bad).is_valid(), "{bad}");
        }
    }

    #[test]
    fn an_action_in_shadow_mode_is_told_apart_from_one_that_changes_something() {
        let settings = json!({"actions": [{"action": "ops.start-vm", "mode": "enforce"}, {"action": "ops.deallocate-vm", "mode": "shadow"}]});
        let mode = |act: &str| mode_for(&asked(act, ""), &place(VM), &settings);
        assert_eq!((mode("ops.start-vm"), mode("ops.deallocate-vm"), mode("change")), (Some("enforce"), Some("shadow"), Some("enforce")));
    }

    #[test]
    fn a_lock_is_named_and_stops_only_what_it_forbids() {
        let lock = json!({"id": "/subscriptions/s/resourceGroups/RG/providers/Microsoft.Authorization/locks/keep",
            "name": "keep", "properties": {"level": "CanNotDelete", "notes": "never delete"}});
        let on = |act: &str| {
            let needs = asked(act, "").needs(&place(VM)).0;
            lock_on(&lock, &place(VM), &needs, act == "delete").expect("the lock holds here")
        };
        assert_eq!((&on("delete")["stops"], &on("ops.start-vm")["stops"]), (&json!(true), &json!(false)));
        assert_eq!(on("delete")["on"], "rg");
        let elsewhere = place("scope-0/resource-group/rg-2");
        assert!(lock_on(&lock, &elsewhere, &[], false).is_none());
    }

    #[test]
    fn azure_says_whether_it_offers_the_type_and_whether_a_policy_refuses_it() {
        let provider = json!({"registrationState": "Registered", "resourceTypes": [
            {"resourceType": "applicationGateways", "locations": ["Korea Central"], "apiVersions": ["2026-08-01-preview", "2026-07-01"]}]});
        let (check, offer) = offer_of(&provider, "applicationgateways", "koreacentral");
        assert_eq!((check, &offer["api_version"]), (Check::Passes, &json!("2026-07-01")));
        assert_eq!(offer_of(&provider, "applicationGateways", "westus").0, Check::Stops);
        assert_eq!(offer_of(&provider, "gateways", "").0, Check::Stops);
        assert_eq!(offer_of(&Value::Null, "x", "").0, Check::Unread);

        let deny = json!({"contentEvaluationResult": {"policyEvaluations": [{"evaluationResult": "NonCompliant",
            "effectDetails": {"policyEffect": "Deny"}, "evaluationDetails": {"reason": "not in this region"},
            "policyInfo": {"policyAssignmentName": "region"}}]}, "fieldRestrictions": []});
        let (check, policy) = policy_of(&deny);
        assert_eq!((check, &policy["refusals"][0]["policy"]), (Check::Stops, &json!("region")));
        assert_eq!(policy_of(&json!({"error": "x"})).0, Check::Unread);
    }

    #[test]
    fn the_executor_answers_for_itself_and_silence_is_no_permission() {
        let needs = vec![String::from("Microsoft.Network/applicationGateways/write")];
        let answer = |roles: Value, denies: Value| Ok((200, json!({"principal_id": "me", "permissions": roles, "deny_assignments": denies})));
        let network = json!([{"actions": ["Microsoft.Network/*"], "notActions": []}]);
        assert_eq!(executor_of(&answer(network.clone(), json!([])), &needs).0, Check::Passes);
        assert_eq!(executor_of(&answer(network, Value::Null), &needs).0, Check::Unread);
        let (check, found) = executor_of(&answer(json!([]), json!([])), &needs);
        assert_eq!((check, &found["missing"]), (Check::Stops, &json!(needs)));
        assert_eq!(executor_of(&Err(String::from("down")), &needs).0, Check::Unread);
        assert_eq!(executor_of(&Ok((502, json!({"message": "executor_identity_unavailable"}))), &needs).0, Check::Unread);
    }

    #[tokio::test]
    async fn nobody_asks_without_signing_in() {
        let answer = handle_judge(State(AzureInventoryObserverState::from_env()), HeaderMap::new(), Json(Asked::default())).await;
        assert!(matches!(answer.status().as_u16(), 401 | 403), "{}", answer.status());
    }

    /// Reads the real Azure with the signed-in developer. Set `FDAI_JUDGE_ASK` to the request.
    #[tokio::test]
    #[ignore = "needs a database and an Azure sign-in"]
    async fn a_real_place_is_judged() {
        let Ok(ask) = std::env::var("FDAI_JUDGE_ASK") else {
            println!("skipped: FDAI_JUDGE_ASK is not set");
            return;
        };
        let asked: Asked = serde_json::from_str(&ask).expect("json");
        let judged = judge(&AzureInventoryObserverState::from_env(), &asked).await;
        println!("{}", serde_json::to_string_pretty(&judged.expect("judged")).expect("json"));
    }
}
