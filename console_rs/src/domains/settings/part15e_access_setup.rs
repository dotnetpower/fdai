// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Permissions that a managed identity of FDAI lacks or does not need. The installer lists what it could
//! not give, and the inventory shows what is there. An Owner gives or takes back one permission with their
//! own Azure sign-in, so the Console itself never holds the right to change permissions. The page may send
//! only the requests of this module.

use super::super::part8_deployment_identities::{LiveRbacSnapshot, ObservedRoleAssignment};
use super::super::part8b_vault_secrets::covers;
use super::{safe_segment, short_hash};
use crate::account_profile::is_uuid;
use fdai_domain_core::conversation_grounding::inside_looks;
use base64::Engine;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const NAME: &str = "fdai-access";
pub(super) const API: &str = "2022-04-01";
const ENV: &str = "FDAI_PENDING_ACCESS_B64";
const SUFFIX: &str = "/providers/Microsoft.Authorization/roleAssignments";
/// What the person who signs in may do on a scope, and which roles they can switch on for a time there. Both only read.
const OWN_RIGHTS: &str = "/providers/Microsoft.Authorization/permissions";
const OWN_ELIGIBLE: &str = "/providers/Microsoft.Authorization/roleEligibilityScheduleInstances";
const OWN_ELIGIBLE_QUERY: &str = "api-version=2020-10-01&$filter=asTarget()";
const DESCRIPTION: &str = "FDAI Console";
const MAX_ROWS: usize = 300;
/// Azure itself ends a role that was requested here, when the directory has Privileged Identity Management.
const TIMED: &str = "/providers/Microsoft.Authorization/roleAssignmentScheduleRequests";
const TIMED_API: &str = "2020-10-01";
/// For how long a role can be given, when it is not given for good.
pub(super) const HOURS: [u64; 3] = [8, 24, 168];
/// A role for one change only. The window takes it back when the change has ended. If somebody closes the window
/// before, the Owners are told after these hours.
const ONCE_HOURS: u64 = 4;
/// Purpose and reason of a permission that a question in the chat needed.
const ASKED: &str = "asked";
/// Azure needs some minutes before a new permission works. A refusal after this time counts again.
const SETTLES_AFTER_MS: u64 = 15 * 60 * 1000;

/// The roles that the installer gives, and what the chat can need beyond them. No other role can be given here, and none of these can give permissions.
const ROLES: [(&str, &str); 20] = [
    ("Reader", "acdd72a7-3385-48ef-bd42-f606fba81ae7"),
    ("Monitoring Reader", "43d0d8ad-25c7-4714-9337-8ba259a9fe05"),
    ("Security Reader", "39bc4728-0917-49c7-9d2c-d95423bc2eb4"),
    ("Log Analytics Reader", "73c42c96-874c-492b-b04d-ab87d138a893"),
    ("Cost Management Reader", "72fafb9e-0641-4937-9268-a91bfd8191a3"),
    ("AcrPull", "7f951dda-4ed3-4680-a7ca-43fe172d538d"),
    ("Key Vault Secrets User", "4633458b-17de-408a-b874-0445c86b69e6"),
    ("Key Vault Secrets Officer", "b86a8fe4-44ce-4948-aee5-eccb2c155cd7"),
    ("Cognitive Services OpenAI User", "5e0bd9bd-7b93-4f28-af87-19fc36ad61bd"),
    ("Cognitive Services OpenAI Contributor", "a001fd3d-188f-4b5d-821b-7da978bf7442"),
    ("Logic App Contributor", "87a39d53-fc1b-424a-814c-f7e04687dc9e"),
    ("Storage File Data SMB MI Admin", "a235d3ee-5935-4cfb-8cc5-a3303ad5995e"),
    ("Container Apps Contributor", "358470bc-b998-42bd-ab17-a7e34c199c0f"),
    ("Container Apps Jobs Contributor", "4e3d2b60-56ae-4dc6-a233-09c8e5a82e68"),
    ("Managed Identity Operator", "f1a07417-d97a-45cb-824c-7a7467783830"),
    ("Container Registry Data Importer and Data Reader", "577a9874-89fd-4f24-9dbd-b5034d0ad23a"),
    // Only asked for when a question in the chat needs them.
    ("Azure Kubernetes Service Cluster User Role", "4abbcc35-e782-43d8-92c5-2d3f1bd2253f"),
    ("Azure Kubernetes Service RBAC Reader", "7f6c6a51-bcf8-42ba-9220-52d62157d7db"),
    ("Key Vault Reader", "21090545-7ca7-4776-b22c-e363652d74d2"),
    ("Monitoring Data Reader", "b0d8363b-8ddd-447d-831f-62ca05bff136"),
];

/// The roles with which the identity that carries out approved changes can change one kind of resource. They are
/// offered only for that identity, only on the one resource of an order, and only when Azure would refuse it.
const CHANGE_ROLES: [(&str, &str); 13] = [
    ("Tag Contributor", "4a9ae827-6dc8-4573-8ac7-8239d42aa03f"),
    ("Disk Snapshot Contributor", "7efff54f-a5b4-42b5-a1c5-5411624893ce"),
    ("Virtual Machine Contributor", "9980e02c-c2be-4d73-94e8-173b1dc7cf3c"),
    ("Network Contributor", "4d97b98b-1d4f-4787-a291-c67834d212e7"),
    ("Storage Account Contributor", "17d1049b-9a84-46fb-8f53-869881c3d3ab"),
    ("Key Vault Contributor", "f25e0fa2-a7c8-4377-a976-54943a77a395"),
    ("Website Contributor", "de139f84-1756-47ae-9be6-808fbbe84772"),
    ("SQL DB Contributor", "9b7fa17d-e63e-47b0-bb0a-15c516ac86ec"),
    ("Log Analytics Contributor", "92aaf0da-9dab-42b6-94a3-d43ce8d16293"),
    ("Container Apps Contributor", "358470bc-b998-42bd-ab17-a7e34c199c0f"),
    ("SQL Security Manager", "056cd41c-7e88-42e1-933e-88ba6a50c9c3"),
    ("SQL Server Contributor", "6d8ee4ec-f05a-4a1d-8b00-a9b17e38b437"),
    ("Web Plan Contributor", "2cc479cb-7b4d-49a8-b449-8c00fd0f0a4b"),
];
/// The parts of FDAI that carry out approved changes, by their names in `azure-identity-manifest.json`.
pub(super) const CHANGERS: [&str; 6] = ["isolated-executor", "core-executor", "devgw-executor", "vertical-change", "vertical-resilience", "vertical-finops"];

/// A role of Azure Data Explorer itself.
const DATA_EXPLORER_ROLE: &str = "AllDatabasesViewer";

/// A role that is asked for. One that changes resources counts only for a change, at one resource.
fn asked_role(one: &Value) -> Option<&'static str> {
    let name = one["role"].as_str().unwrap_or_default();
    if one["for_change"] != true {
        return role_id(name);
    }
    let at_resource = one["scope"].as_str().is_some_and(|scope| scope.split('/').count() >= 9);
    CHANGE_ROLES.iter().find(|(role, _)| at_resource && role.eq_ignore_ascii_case(name.trim())).map(|(_, id)| *id)
}

/// Whether the identity that carries out approved changes needs this role to change one resource.
fn is_for_change(component: &str, role: &str) -> bool {
    CHANGERS.contains(&component) && CHANGE_ROLES.iter().any(|(known, _)| known.eq_ignore_ascii_case(role))
}

fn role_id(name: &str) -> Option<&'static str> {
    ROLES.iter().find(|(role, _)| role.eq_ignore_ascii_case(name.trim())).map(|(_, id)| *id)
}

/// One permission that the installer could not give.
#[derive(Clone, Debug, Default, Deserialize)]
struct Pending {
    /// Part of FDAI: core, console, operator, lifecycle-agent or readers.
    #[serde(default)]
    c: String,
    #[serde(default)]
    n: String,
    /// Object IDs, separated by commas.
    #[serde(default)]
    p: String,
    #[serde(default)]
    r: String,
    #[serde(default)]
    s: String,
    /// What the permission is for.
    #[serde(default)]
    w: String,
}

fn pending_rows(raw: &str) -> Vec<Pending> {
    let raw = raw.trim().trim_end_matches('=');
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(raw).unwrap_or_default();
    let rows: Vec<Pending> = serde_json::from_slice(&bytes).unwrap_or_default();
    rows.into_iter().take(MAX_ROWS).collect()
}

/// Whether this is the whole ID of a management group, a subscription, or something inside a subscription.
fn is_scope(scope: &str) -> bool {
    let parts: Vec<&str> = scope.split('/').collect();
    if scope.len() > 600 || parts.len() < 3 || !parts[0].is_empty() || !parts[1..].iter().all(|p| safe_segment(p)) {
        return false;
    }
    let is = |i: usize, word: &str| parts.get(i).is_some_and(|p| p.eq_ignore_ascii_case(word));
    (is(1, "subscriptions") && is_uuid(parts[2]) && parts.len() % 2 == 1)
        || (parts.len() == 5 && is(1, "providers") && is(2, "Microsoft.Management") && is(3, "managementGroups"))
}

fn guid_of(role_definition: &str) -> String {
    role_definition.rsplit('/').next().unwrap_or_default().to_ascii_lowercase()
}

/// The name of the last step that a person made here for one principal, role and place. Azure and the
/// inventory write the same place with different letters (`resourceGroups`, `resourcegroups`).
fn part_key(principal: &str, role: &str, scope: &str) -> String {
    short_hash(&format!("{principal}|{role}|{scope}").to_ascii_lowercase(), 32)
}

/// The assignment always gets the same name, so asking twice does not make two.
fn assignment_name(principal: &str, role: &str, scope: &str) -> String {
    let h = part_key(principal, role, scope);
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// What does not work without a permission.
fn effect(purpose: &str, role: &str, component: &str) -> (&'static str, &'static str) {
    if matches!(purpose, ASKED | "taken") && is_for_change(component, role) {
        return ("승인해도 FDAI가 이 리소스를 변경하지 못합니다.", "FDAI cannot change this resource, even after an approval.");
    }
    match (purpose, role) {
        (ASKED | "taken", "Azure Kubernetes Service Cluster User Role") => ("채팅이 이 AKS 클러스터 안을 읽지 못합니다.", "The chat cannot look inside this AKS cluster."),
        (ASKED | "taken", "Azure Kubernetes Service RBAC Reader") => ("채팅이 이 클러스터의 파드, 이벤트, 로그를 읽지 못합니다.", "The chat cannot read the pods, events and logs of this cluster."),
        (ASKED | "taken", "Key Vault Reader") => ("채팅이 이 Key Vault의 만료일을 읽지 못합니다. 이 권한으로 비밀값은 볼 수 없습니다.", "The chat cannot read the expiry dates in this Key Vault. The permission does not show any secret."),
        (ASKED | "taken", "Monitoring Data Reader") => ("채팅이 이 Azure Monitor 작업 영역의 Prometheus 메트릭을 읽지 못합니다.", "The chat cannot read the Prometheus metrics in this Azure Monitor workspace."),
        ("observe" | ASKED, "Reader") | ("observe", _) | ("taken", "Reader") => ("이 범위의 리소스를 읽지 못해 화면과 탐지에서 빠집니다.", "Resources in this scope are not read, so they are missing on the screens and in detection."),
        ("observe-more" | "taken" | ASKED, "Cost Management Reader") => ("이 범위의 비용이 보이지 않습니다.", "The cost of this scope is not shown."),
        ("observe-more" | "taken" | ASKED, "Security Reader") => ("Defender for Cloud가 찾은 문제를 보여 주지 못합니다.", "Problems found by Defender for Cloud are not shown."),
        ("observe-more" | "taken" | ASKED, "Monitoring Reader") => ("이 범위의 메트릭과 Azure 경고를 읽지 못합니다.", "Metrics and Azure alerts of this scope are not read."),
        ("observe-more" | "taken" | ASKED, "Log Analytics Reader") => ("이 범위의 로그로 하는 탐지가 동작하지 않습니다.", "Detections that use the logs of this scope do not work."),
        ("observe-fast", _) => ("구독이 많을 때 리소스 수집이 느려집니다. 다른 기능에는 영향이 없습니다.", "Reading resources is slower with many subscriptions. Nothing else is affected."),
        ("console-logs", _) => ("콘솔 화면과 대화에서 로그를 조회하지 못합니다.", "The screens and the chat cannot query logs."),
        ("ai-chat", _) if component == "core" => ("AI를 쓰는 분석이 동작하지 않습니다. 규칙으로 하는 탐지는 그대로입니다.", "Analysis that uses AI does not work. Detection by rules is not affected."),
        ("ai-chat", _) => ("대화와 AI 요약이 동작하지 않습니다.", "The chat and the AI summaries do not work."),
        ("ai-models", _) => ("콘솔이 새 AI 모델을 만들지 못합니다. 이미 있는 모델은 계속 씁니다.", "The Console cannot create new AI models. Existing models keep working."),
        ("images", _) => ("이 레지스트리의 이미지를 읽지 못해, 그 이미지를 쓰는 서비스의 취약점을 확인하지 못합니다.", "Images in this registry are not read, so the services that run them are not checked for vulnerabilities."),
        ("agent-update", _) => ("Hub에서 시작한 업데이트를 적용하지 못합니다.", "An update that starts in the Hub cannot be applied."),
        _ => ("이 권한을 쓰는 기능이 동작하지 않습니다.", "Functions that use this permission do not work."),
    }
}

fn pair((ko, en): (&str, &str)) -> Value {
    json!({ "ko": ko, "en": en })
}

fn grant_part(principal: &str, role: &str, scope: &str) -> Value {
    json!({
        "principal": principal,
        "path": format!("{scope}{SUFFIX}/{}", assignment_name(principal, role, scope)),
        "timed_path": format!("{scope}{TIMED}"),
        "timed_query": format!("api-version={TIMED_API}"),
        "timed_body": { "properties": {
            "roleDefinitionId": format!("/providers/Microsoft.Authorization/roleDefinitions/{role}"),
            "principalId": principal,
            "requestType": "AdminAssign",
            "justification": DESCRIPTION,
            "scheduleInfo": { "expiration": { "type": "AfterDuration", "duration": "" } }
        } },
        "list_path": format!("{scope}{SUFFIX}"),
        "list_query": format!("api-version={API}&$filter=atScope()%20and%20assignedTo('{principal}')"),
        "body": { "properties": {
            "roleDefinitionId": format!("/providers/Microsoft.Authorization/roleDefinitions/{role}"),
            "principalId": principal,
            "description": DESCRIPTION
        } }
    })
}

/// The body of a request that ends by itself after one of the offered times.
fn is_timed_body(planned: &Value, body: &Value) -> bool {
    HOURS.iter().any(|hours| {
        let mut wanted = planned.clone();
        wanted["properties"]["scheduleInfo"]["expiration"]["duration"] = json!(format!("PT{hours}H"));
        !planned.is_null() && wanted == *body
    })
}

/// Rows of the plan: what is missing, what can be taken back, and what the Console cannot do.
#[derive(Default)]
pub(super) struct Access {
    pub grants: Vec<Value>,
    pub revokes: Vec<Value>,
    pub by_hand: Vec<Value>,
}

/// The place of a permission, as people read it.
fn place_name(scope: &str, names: &Value) -> Value {
    let parts: Vec<&str> = scope.split('/').collect();
    let last = parts.last().copied().unwrap_or_default();
    let subscription = || {
        let id = parts.get(2).copied().unwrap_or_default();
        let known = names["subscriptions"].as_array()?.iter().find(|s| s["id"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(id)))?;
        known["name"].as_str().filter(|n| !n.is_empty())
    };
    match parts.len() {
        3 if parts[1] == "groups" => json!({ "ko": "읽기 그룹", "en": "Reader group" }),
        3 => {
            let name = subscription().unwrap_or(last);
            json!({ "ko": format!("구독 {name}"), "en": format!("Subscription {name}") })
        }
        5 if parts[1].eq_ignore_ascii_case("providers") => json!({ "ko": format!("관리 그룹 {last}"), "en": format!("Management group {last}") }),
        5 => json!({ "ko": format!("리소스 그룹 {last}"), "en": format!("Resource group {last}") }),
        _ => json!({ "ko": last, "en": last }),
    }
}

/// One part of FDAI with the roles that its identities hold, or `None` when it is not installed.
pub(super) fn account_for_chat(entry: &Value, names: &Value) -> Option<Value> {
    let instances = entry["observed_instances"].as_array().filter(|i| !i.is_empty())?;
    let mut seen = BTreeSet::new();
    let roles: Vec<Value> = instances
        .iter()
        .flat_map(|i| i["roles"].as_array().into_iter().flatten())
        .filter(|r| seen.insert((r["role_name"].to_string(), r["scope"].to_string().to_ascii_lowercase())))
        .map(|r| json!({ "role": r["role_name"], "place": place_name(r["scope"].as_str().unwrap_or_default(), names) }))
        .collect();
    Some(json!({
        "part": { "ko": entry["display_name_ko"], "en": entry["display_name_en"] },
        "names": instances.iter().map(|i| &i["name"]).collect::<Vec<_>>(),
        "group": entry["id"].as_str().and_then(|id| id.split_once('@')?.1.rsplit('/').next()),
        "roles": roles, "not_held": entry["missing_required_roles"]
    }))
}

impl Access {
    pub(super) fn named(mut self, names: &Value) -> Self {
        for row in self.grants.iter_mut().chain(&mut self.revokes).chain(&mut self.by_hand) {
            if row["place"].is_null() {
                row["place"] = place_name(row["scope"].as_str().unwrap_or_default(), names);
            }
        }
        self
    }

    pub(super) fn targets(&self) -> Vec<Value> {
        self.grants.iter().chain(&self.revokes).cloned().collect()
    }
}

struct Known<'a> {
    assignments: &'a [ObservedRoleAssignment],
    /// Last steps made here, by `part_key`.
    steps: &'a Map<String, Value>,
}

/// Whether the time that a person chose for this role is over.
fn is_over(step: &Value) -> bool {
    step["state"] == "granted" && step["until_ms"].as_u64().is_some_and(|until| until <= super::now_ms())
}

impl Known<'_> {
    /// The last step, unless the time of the role is over. Then only Azure can say whether the role is still there.
    fn step(&self, principal: &str, role: &str, scope: &str) -> Option<&str> {
        self.steps.get(&part_key(principal, role, scope)).filter(|step| !is_over(step))?["state"].as_str()
    }

    /// Whether this is still the role whose time is over. One that the design needs can have been given again for
    /// good later, for example by an update: that one is newer than the end of the time, and nobody takes it back.
    fn time_is_over(&self, held: &ObservedRoleAssignment, role: &str, extra: bool) -> bool {
        let Some(step) = self.steps.get(&part_key(&held.principal_id, role, &held.scope)).filter(|step| is_over(step)) else { return false };
        let given = fdai_domain_core::anti_hallucination::parse_rfc3339_epoch_secs(&held.created_on);
        extra || given.zip(step["until_ms"].as_i64()).is_some_and(|(given, until)| given * 1_000 <= until)
    }

    fn has(&self, principal: &str, role: &str, scope: &str) -> bool {
        match self.step(principal, role, scope) {
            Some("granted") => return true,
            Some("revoked") => return false,
            _ => {}
        }
        self.assignments.iter().any(|a| {
            a.principal_id.eq_ignore_ascii_case(principal) && guid_of(&a.role_definition_id) == role && covers(&a.scope, scope)
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn grant_row(known: &Known<'_>, reason: &str, component: &str, name: &str, principals: &[&str], role: &str, scope: &str, purpose: &str) -> Option<Value> {
    let all = ROLES.iter().chain(CHANGE_ROLES.iter().filter(|_| CHANGERS.contains(&component)));
    let role = all.into_iter().find(|(known, _)| known.eq_ignore_ascii_case(role))?;
    if !is_scope(scope) || !principals.iter().all(|p| is_uuid(p)) {
        return None;
    }
    let missing: Vec<&str> = principals.iter().copied().filter(|p| !known.has(p, role.1, scope)).collect();
    if missing.is_empty() {
        return None;
    }
    // Somebody took it back on purpose. It stays on the list, but is no longer reported as missing.
    let reason = if missing.iter().all(|p| known.step(p, role.1, scope) == Some("revoked")) { "taken" } else { reason };
    let key = short_hash(&format!("grant|{name}|{}|{scope}|{}", role.1, principals[0]), 16);
    let command: Vec<String> = missing
        .iter()
        .map(|p| format!("az role assignment create --assignee-object-id {p} --role \"{}\" --scope \"{scope}\"", role.0))
        .collect();
    Some(json!({
        "path": key, "key": key, "change": "grant", "reason": reason, "component": component, "name": name,
        "role": role.0, "role_id": role.1, "scope": scope, "effect": pair(effect(purpose, role.0, component)),
        "parts": missing.iter().map(|p| grant_part(p, role.1, scope)).collect::<Vec<_>>(),
        "own_rights": format!("{scope}{OWN_RIGHTS}"), "own_eligible": format!("{scope}{OWN_ELIGIBLE}"), "own_eligible_query": OWN_ELIGIBLE_QUERY,
        // The hours after which the Owners are told, for a role that is only needed while one change runs.
        "once_hours": is_for_change(component, role.0).then_some(ONCE_HOURS),
        "command": command.join("\n")
    }))
}

/// A role in the design that this identity holds, or one that it should not have.
pub(super) struct Held<'a> {
    pub entry: &'a Value,
    pub name: &'a str,
    pub assignment: &'a ObservedRoleAssignment,
}

pub(super) fn revoke_row(held: &Held<'_>, reason: &str, blocked: bool, effect: Value) -> Option<Value> {
    let a = held.assignment;
    let role = guid_of(&a.role_definition_id);
    if !is_scope(&a.scope) || !is_uuid(&a.principal_id) || !is_uuid(&a.name) || !is_uuid(&role) {
        return None;
    }
    let path = format!("{}{SUFFIX}/{}", a.scope, a.name);
    let key = short_hash(&format!("revoke|{path}"), 16);
    Some(json!({
        "path": key, "key": key, "change": "revoke", "reason": reason, "component": held.entry["entry_id"], "name": held.name,
        "role": a.role_name, "role_id": role, "scope": a.scope, "effect": effect, "blocked": blocked,
        "parts": [{ "principal": a.principal_id, "path": path }],
        "command": format!("az role assignment delete --ids \"{path}\"")
    }))
}

/// The four narrow roles that replace Contributor of an update agent, as `(role, scope)`.
fn agent_roles(agent: &str, group: &str, known: &Known<'_>, core_name: Option<&str>) -> Option<Vec<(&'static str, String)>> {
    let registry = known
        .assignments
        .iter()
        .find(|a| a.principal_id.eq_ignore_ascii_case(agent) && guid_of(&a.role_definition_id) == ROLES[5].1 && covers(group, &a.scope))?;
    let core = format!("{group}/providers/Microsoft.ManagedIdentity/userAssignedIdentities/{}", core_name?);
    Some(vec![
        (ROLES[12].0, group.to_string()),
        (ROLES[13].0, group.to_string()),
        (ROLES[14].0, core),
        (ROLES[15].0, registry.scope.clone()),
    ])
}

/// The resource group of an account of the design, which stands for one installation.
fn installation(entry: &Value) -> &str {
    let id = entry["observed_instances"][0]["resource_id"].as_str().and_then(|id| id.split_once("/providers/"));
    id.map(|(place, _)| place).or(entry["installation"].as_str()).unwrap_or_default()
}

/// The place of a permission whose exact scope is not known here.
fn planned_place(kind: &str) -> Value {
    pair(match kind {
        "key_vault_secret" => ("Key Vault의 비밀값", "Secrets in Key Vault"),
        "container_registry" => ("컨테이너 레지스트리", "Container registry"),
        "watched_scope" | "subscription" | "target_subscriptions" | "management_group_or_target_subscriptions" => ("관제하는 범위", "Watched scope"),
        _ => ("설계에 정한 범위", "The scope in the design"),
    })
}

/// Where one account of the design still needs `role`, as far as the inventory shows it for sure. It never
/// goes beyond a scope that this installation already uses for the same purpose.
fn wanted_scopes(role: &Value, principal: &str, entry: &Value, rows: &[Value], known: &Known<'_>) -> Vec<String> {
    let of = |v: &Value, key: &str| v[key].as_str().unwrap_or_default().to_string();
    let same_place: BTreeSet<String> = rows
        .iter()
        .filter(|r| r["entry_id"].as_str().is_some_and(|id| id.starts_with("installed-")) && installation(r) == installation(entry))
        .flat_map(|r| r["observed_instances"].as_array().into_iter().flatten().map(|i| of(i, "principal_id").to_ascii_lowercase()))
        .collect();
    let core = rows.iter().find(|r| r["entry_id"] == "installed-core" && installation(r) == installation(entry)).map(|r| of(&r["observed_instances"][0], "principal_id"));
    let held = |principals: &dyn Fn(&str) -> bool, roles: &[(&str, &str)]| -> Vec<String> {
        let mut found: Vec<String> = known.assignments.iter()
            .filter(|a| principals(&a.principal_id.to_ascii_lowercase()) && roles.iter().any(|r| r.1 == guid_of(&a.role_definition_id)))
            .map(|a| a.scope.clone())
            .collect();
        found.sort_by_key(|s| s.to_ascii_lowercase());
        found.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        found
    };
    match role["scope_kind"].as_str().unwrap_or_default() {
        "key_vault_secret" => entry["missing_secrets"].as_array().into_iter().flatten()
            .filter(|s| s["principal_id"] == principal).map(|s| of(s, "scope")).collect(),
        "container_registry" => {
            // An identity of the Hub may also read the registry of a release, which is not the one of this installation.
            let group = format!("/resourcegroups/{}/", installation(entry).rsplit('/').next().unwrap_or_default().to_ascii_lowercase());
            let used: Vec<String> = held(&|p| same_place.contains(p), &ROLES[5..6]).into_iter().filter(|s| s.to_ascii_lowercase().contains(&group)).collect();
            if used.len() == 1 { used } else { Vec::new() }
        }
        "watched_scope" | "target_subscriptions" | "management_group_or_target_subscriptions" => {
            let whole = entry["missing_required_roles"].as_array().is_some_and(|m| m.contains(&role["role_name"]));
            if !whole {
                return entry["partial_subscription_gaps"].as_array().into_iter().flatten()
                    .filter(|g| g["missing_roles"].as_array().is_some_and(|m| m.contains(&role["role_name"])))
                    .map(|g| format!("/subscriptions/{}", of(g, "subscription_id"))).collect();
            }
            // The Core service watches everything that FDAI watches.
            // An installation can be limited to its own resource group.
            let own = installation(entry).rsplit('/').next().unwrap_or_default();
            let is_own_group = |s: &str| s.split('/').count() == 5 && !own.is_empty() && s.rsplit('/').next().is_some_and(|g| g.eq_ignore_ascii_case(own));
            let Some(core) = core.filter(|c| is_uuid(c)) else { return Vec::new() };
            let watched: Vec<String> = held(&|p| p.eq_ignore_ascii_case(&core), &ROLES[..5]).into_iter()
                .filter(|s| s.split('/').count() == 3 || s.to_ascii_lowercase().contains("/managementgroups/") || is_own_group(s)).collect();
            watched.iter().filter(|s| !watched.iter().any(|w| !w.eq_ignore_ascii_case(s) && covers(w, s))).cloned().collect()
        }
        _ => Vec::new(),
    }
}

/// Permissions that the comparison of the screen misses. An older installation left no list of its own.
fn design_rows(out: &mut Access, asked: &[Pending], rows: &[Value], snapshot: &LiveRbacSnapshot, known: &Known<'_>) {
    for entry in rows {
        let instances = entry["observed_instances"].as_array().map(Vec::as_slice).unwrap_or_default();
        let gap = |role: &Value| {
            entry["missing_required_roles"].as_array().is_some_and(|m| m.contains(role))
                || entry["partial_subscription_gaps"].as_array().into_iter().flatten().any(|g| g["missing_roles"].as_array().is_some_and(|m| m.contains(role)))
        };
        for role in entry["expected_roles"].as_array().into_iter().flatten().filter(|r| r["optional_flag"].is_null() && gap(&r["role_name"])) {
            let role_name = role["role_name"].as_str().unwrap_or_default();
            let text = |key: &str| role[key].as_str().unwrap_or_default();
            let effect = pair((&format!("지금 못 하는 일: {}", text("purpose_ko")), &format!("Not possible now: {}", text("purpose_en"))));
            let pool = entry["entry_id"] == "arg-uami-pool";
            let mut open: Vec<&str> = Vec::new();
            // Accounts that need the same permission on the same scope are one row.
            let mut wanted: BTreeMap<String, (&str, Vec<&str>)> = BTreeMap::new();
            for instance in instances {
                let name = instance["name"].as_str().unwrap_or_default();
                let mut principal = instance["principal_id"].as_str().unwrap_or_default();
                // The identities of a pool may get their role through one group.
                if let Some(group) = snapshot.identities.iter().find(|i| pool && i.principal_id == principal).map(|i| i.reader_group.as_str()).filter(|g| !g.is_empty()) {
                    principal = group;
                }
                let by_installer = asked.iter().any(|a| a.r.eq_ignore_ascii_case(role_name) && a.p.split(',').any(|p| p.trim().eq_ignore_ascii_case(principal)));
                let changed_here = role_id(role_name).is_some_and(|id| {
                    known.steps.values().any(|s| s["principal"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(principal)) && s["role"].as_str().and_then(role_id) == Some(id))
                });
                // In a pool only some identities may lack the role.
                let has = pool && instance["roles"].as_array().is_some_and(|r| !r.is_empty());
                if by_installer || has {
                    continue;
                }
                let scopes = wanted_scopes(role, principal, entry, rows, known);
                if role_id(role_name).is_some() && is_uuid(principal) && !scopes.is_empty() && scopes.iter().all(|s| is_scope(s)) {
                    for scope in scopes {
                        let accounts = &mut wanted.entry(scope).or_insert((name, Vec::new())).1;
                        if !accounts.contains(&principal) {
                            accounts.push(principal);
                        }
                    }
                } else if !changed_here {
                    open.push(name);
                }
            }
            let component = entry["entry_id"].as_str().unwrap_or_default().trim_start_matches("installed-");
            for (scope, (name, principals)) in &wanted {
                out.grants.extend(grant_row(known, "design", component, name, principals, role_name, scope, "").map(|mut row| {
                    row["effect"] = effect.clone();
                    row
                }));
            }
            if let Some(first) = open.first() {
                out.by_hand.push(json!({ "key": short_hash(&format!("design|{}|{role_name}", entry["id"]), 16), "change": "by_hand", "reason": "design", "name": first,
                    "component": entry["entry_id"], "role": role_name, "scope": "", "place": planned_place(text("scope_kind")), "effect": effect,
                    "count": open.len(), "command": "" }));
            }
        }
    }
}

/// Registries that hold images of running services which the Console may not read. With two installations it is
/// not known which of them runs this Console, so nothing is offered.
fn registry_rows(out: &mut Access, registries: &Value, rows: &[Value], known: &Known<'_>) {
    let consoles: Vec<&Value> = rows.iter().filter(|r| r["entry_id"] == "installed-console").flat_map(|r| r["observed_instances"].as_array().into_iter().flatten()).collect();
    let [console] = consoles[..] else { return };
    let (Some(principal), Some(name)) = (console["principal_id"].as_str(), console["name"].as_str()) else { return };
    let role = ROLES[5];
    for scope in registries.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let path = format!("{scope}{SUFFIX}/{}", assignment_name(principal, role.1, scope));
        if !out.grants.iter().any(|g| g["parts"][0]["path"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(&path))) {
            out.grants.extend(grant_row(known, "images", "console", name, &[principal], role.0, scope, "images"));
        }
    }
}

/// `design` is the comparison of the screen, and `steps` holds what people did here before.
pub(super) fn plan(pending: &str, snapshot: &LiveRbacSnapshot, design: &Value, steps: &Map<String, Value>) -> Access {
    let known = Known { assignments: &snapshot.role_assignments, steps };
    let mut out = Access::default();
    let asked = pending_rows(pending);
    for row in &asked {
        let principals: Vec<&str> = row.p.split(',').map(str::trim).filter(|p| !p.is_empty()).collect();
        let effect_of = pair(effect(&row.w, &row.r, &row.c));
        if let Some(group) = row.s.strip_prefix("/groups/").filter(|g| is_uuid(g) && principals.iter().all(|p| is_uuid(p))) {
            let command: Vec<String> = principals.iter().map(|p| format!("az ad group member add --group {group} --member-id {p}")).collect();
            out.by_hand.push(json!({ "key": short_hash(&row.s, 16), "change": "by_hand", "name": row.n, "component": row.c, "role": row.r, "scope": row.s,
                "effect": effect_of, "count": principals.len(), "command": command.join("\n") }));
        } else if role_id(&row.r).is_none() || principals.is_empty() || !principals.iter().all(|p| is_uuid(p)) || !is_scope(&row.s) {
            out.by_hand.push(json!({ "key": short_hash(&format!("{}|{}|{}", row.n, row.r, row.s), 16), "change": "by_hand", "name": row.n, "component": row.c,
                "role": row.r, "scope": row.s, "effect": effect_of, "count": principals.len(), "command": "" }));
        } else {
            out.grants.extend(grant_row(&known, "pending", &row.c, &row.n, &principals, &row.r, &row.s, &row.w));
        }
    }

    let rows = design["identities"].as_array().map(Vec::as_slice).unwrap_or_default();
    let list = |v: &Value, key: &str| -> Vec<Value> { v[key].as_array().cloned().unwrap_or_default() };
    design_rows(&mut out, &asked, rows, snapshot, &known);
    registry_rows(&mut out, &design["image_registries"], rows, &known);
    let core_of = |entry: &Value| {
        let core = rows.iter().find(|r| r["entry_id"] == "installed-core" && installation(r) == installation(entry))?;
        core["observed_instances"][0]["name"].as_str().filter(|n| safe_segment(n))
    };
    for entry in rows {
        let installed = entry["entry_id"].as_str().is_some_and(|id| id.starts_with("installed-"));
        for instance in list(entry, "observed_instances") {
            let (Some(principal), Some(name)) = (instance["principal_id"].as_str().filter(|p| is_uuid(p)), instance["name"].as_str()) else {
                continue;
            };
            for assignment in snapshot.role_assignments.iter().filter(|a| a.principal_id.eq_ignore_ascii_case(principal)) {
                let role = guid_of(&assignment.role_definition_id);
                let step = known.step(principal, &role, &assignment.scope);
                if step == Some("revoked") {
                    continue;
                }
                let held = Held { entry, name, assignment };
                let same = |r: &Value, scope: &str| r["role_name"] == assignment.role_name.as_str() && r[scope] == assignment.scope.as_str();
                let extra = list(entry, "unexpected_roles").iter().any(|r| same(r, "scope")) || list(entry, "forbidden_hits").iter().any(|r| same(r, "scope"));
                let wide = list(entry, "scope_escalations").iter().any(|r| same(r, "actual_scope") && r["severity"] != "low");
                let planned = list(entry, "expected_roles")
                    .into_iter()
                    .find(|r| r["role_name"].as_str().is_some_and(|n| super::super::part8_deployment_identities::role_satisfies_expected(&assignment.role_name, n)));
                if known.time_is_over(assignment, &role, extra) {
                    out.revokes.extend(revoke_row(&held, "over", false, pair((
                        "정한 시간이 끝났지만 Azure에 아직 남아 있는 권한입니다.",
                        "The chosen time is over, but the permission is still there in Azure."))));
                } else if extra && step == Some("granted") {
                    let (ko, en) = effect(ASKED, &assignment.role_name, entry["entry_id"].as_str().unwrap_or_default());
                    out.revokes.extend(revoke_row(&held, "console", false, pair((&format!("질문이나 변경에 필요해 여기서 준 권한입니다. 회수하면: {ko}"), &format!("It was given here for a question or a change. Without it: {en}")))));
                } else if extra && entry["entry_id"] == "installed-agent" && role == "b24988ac-6180-42a0-ab88-20f7382dd24c" {
                    // An update needs one of the two: Contributor, or the four narrow roles.
                    let narrow = agent_roles(principal, &assignment.scope, &known, core_of(entry));
                    let ready = narrow.as_ref().is_some_and(|roles| roles.iter().all(|(r, s)| role_id(r).is_some_and(|id| known.has(principal, id, s))));
                    for (role, scope) in narrow.into_iter().flatten() {
                        out.grants.extend(grant_row(&known, "narrow", "lifecycle-agent", name, &[principal], role, &scope, "agent-update"));
                    }
                    out.revokes.extend(revoke_row(&held, "narrow", !ready, pair((
                        "업데이트에는 좁은 권한 4개면 충분합니다. 이 권한은 리소스 그룹의 모든 것을 바꿀 수 있어 필요 이상입니다.",
                        "Four narrow permissions are enough for an update. This one can change everything in the resource group."))));
                } else if extra {
                    out.revokes.extend(revoke_row(&held, "extra", false, pair((
                        "FDAI 설계에 없는 권한입니다. 회수해도 FDAI 기능은 그대로입니다.",
                        "It is not in the design of FDAI. FDAI keeps working without it."))));
                } else if wide {
                    let narrower = snapshot.role_assignments.iter().any(|a| {
                        a.principal_id.eq_ignore_ascii_case(principal) && guid_of(&a.role_definition_id) == role && a.scope != assignment.scope && covers(&assignment.scope, &a.scope)
                    });
                    out.revokes.extend(revoke_row(&held, "wide", !narrower, pair((
                        "설계보다 넓은 범위에 준 권한입니다.", "It is given on a wider scope than planned."))));
                } else if let Some(planned) = planned.filter(|r| step == Some("granted") || (installed && !r["optional_flag"].is_null())) {
                    let reason = if step == Some("granted") { "console" } else { "optional" };
                    let (ko, en) = (planned["purpose_ko"].as_str().unwrap_or_default(), planned["purpose_en"].as_str().unwrap_or_default());
                    out.revokes.extend(revoke_row(&held, reason, false, pair((&format!("회수하면 못 하는 일: {ko}"), &format!("Without it this stops: {en}")))));
                }
            }
        }
    }

    once_rows(&mut out, steps);

    // What somebody took back here can be given again.
    let offered: BTreeSet<String> = out.grants.iter().flat_map(|g| list(g, "parts").into_iter().filter_map(|p| Some(p["path"].as_str()?.to_ascii_lowercase())).collect::<Vec<_>>()).collect();
    for step in steps.values().filter(|s| s["state"] == "revoked") {
        let text = |key: &str| step[key].as_str().unwrap_or_default();
        let (principal, role, scope) = (text("principal"), text("role"), text("scope"));
        let Some(id) = role_id(role) else { continue };
        if !offered.contains(&format!("{scope}{SUFFIX}/{}", assignment_name(principal, id, scope)).to_ascii_lowercase()) {
            out.grants.extend(grant_row(&known, "taken", text("component"), text("name"), &[principal], role, scope, "taken"));
        }
    }
    out.grants.truncate(MAX_ROWS);
    out.revokes.truncate(MAX_ROWS);
    out
}

/// A role that was given for one change can be taken back at once, before the inventory has read it.
fn once_rows(out: &mut Access, steps: &Map<String, Value>) {
    for step in steps.values().filter(|s| s["once"] == true && s["state"] == "granted" && !is_over(s)) {
        let text = |key: &str| step[key].as_str().unwrap_or_default();
        let (principal, role, scope) = (text("principal"), text("role"), text("scope"));
        let Some((_, id)) = CHANGE_ROLES.iter().find(|(known, _)| *known == role) else { continue };
        let given = ObservedRoleAssignment {
            name: assignment_name(principal, id, scope),
            principal_id: principal.to_string(),
            role_definition_id: format!("/providers/Microsoft.Authorization/roleDefinitions/{id}"),
            role_name: role.to_string(),
            scope: scope.to_string(),
            ..ObservedRoleAssignment::default()
        };
        let entry = json!({ "entry_id": step["component"] });
        let held = Held { entry: &entry, name: text("name"), assignment: &given };
        let words = pair(("변경 한 번을 위해 준 권한입니다. 변경이 끝났으면 회수하세요.", "It was given for one change. Take it back when the change has ended."));
        let Some(row) = revoke_row(&held, "once", false, words) else { continue };
        let same = |r: &Value| r["parts"][0]["path"].as_str().zip(row["parts"][0]["path"].as_str()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
        match out.revokes.iter_mut().find(|r| same(r)) {
            Some(known) => *known = row,
            None => out.revokes.push(row),
        }
    }
}

/// The name and the part of FDAI of one of its own identities.
fn own_account<'a>(principal: &str, snapshot: &'a LiveRbacSnapshot, design: &'a Value) -> Option<(&'a str, &'a str)> {
    let planned = design["identities"].as_array().into_iter().flatten().find_map(|entry| {
        let instance = entry["observed_instances"].as_array()?.iter().find(|i| i["principal_id"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(principal)))?;
        Some((instance["name"].as_str()?, entry["entry_id"].as_str()?.trim_start_matches("installed-")))
    });
    planned.or_else(|| snapshot.identities.iter().find(|i| i.principal_id.eq_ignore_ascii_case(principal)).map(|i| (i.name.as_str(), "core")))
}

/// Adds what a question in the chat needed and Azure refused. `asked` comes from Core, never from a page, and
/// only an identity of FDAI can get a role here.
pub(super) fn add_asked(out: &mut Access, snapshot: &LiveRbacSnapshot, design: &Value, steps: &Map<String, Value>, asked: &[Value]) {
    for one in asked {
        let text = |key: &str| one[key].as_str().unwrap_or_default();
        let (principal, role, scope) = (text("principal"), text("role"), text("scope"));
        let (Some(id), Some((name, component))) = (asked_role(one), own_account(principal, snapshot, design)) else { continue };
        if one["for_change"] == true && !CHANGERS.contains(&component) {
            continue;
        }
        let key = part_key(principal, id, scope);
        // A role that was given for a time is not missing afterwards, until a question needs it again.
        if steps.get(&key).is_some_and(|s| is_over(s) && s["until_ms"].as_u64() > one["at_ms"].as_u64()) {
            continue;
        }
        let mut steps = steps.clone();
        let refused_later = |s: &Value| s["state"] == "granted" && s["at_ms"].as_u64().unwrap_or(0) + SETTLES_AFTER_MS < one["at_ms"].as_u64().unwrap_or(0);
        if steps.get(&key).is_some_and(refused_later) {
            steps.remove(&key);
        }
        let known = Known { assignments: &snapshot.role_assignments, steps: &steps };
        let path = format!("{scope}{SUFFIX}/{}", assignment_name(principal, id, scope));
        let offered = out.grants.iter().any(|g| g["parts"].as_array().into_iter().flatten().any(|p| p["path"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(&path))));
        if !offered && out.grants.len() < MAX_ROWS {
            out.grants.extend(grant_row(&known, ASKED, component, name, &[principal], role, scope, ASKED));
        }
    }
}

/// What the chat shows about one refused read: the row of the plan when it can be given here, or what to
/// send to an administrator.
pub(super) fn need_for_chat(one: &Value, plan: &Access, snapshot: &LiveRbacSnapshot, design: &Value, names: &Value) -> Option<Value> {
    let text = |key: &str| one[key].as_str().unwrap_or_default();
    let (principal, role, scope) = (text("principal"), text("role"), text("scope"));
    if one["only_lent"] == true && is_scope(scope) {
        let inside = (one["detail"].is_object()).then(|| {
            // Exactly these fields come back with the yes, so what runs is what was shown.
            let mut inside = one["detail"].clone();
            inside["target"] = json!(scope);
            inside["commands"] = json!(inside_looks::commands(scope, one["detail"]["windows"] == true, &one["detail"]));
            inside
        });
        // FDAI never gets this role, so there is nothing to give and nothing to ask an administrator for.
        return Some(json!({
            "key": null, "role": role, "scope": scope, "place": place_name(scope, names), "account": own_account(principal, snapshot, design).map(|(name, _)| name),
            "is_person": one["is_person"], "lendable": one["lendable"], "settling": false, "only_lent": true, "inside": inside,
            "effect": pair(match role {
                _ if inside.as_ref().is_some_and(|inside| inside["look"] == "cpu") => ("60초 동안 CPU를 쓰는 메서드와 스레드를 읽습니다. Java는 표본을 뽑을 때마다 몇 밀리초 멈출 수 있습니다", "Reads for 60 seconds which methods and threads use the processor. Java may pause for some milliseconds at each sample"),
                _ if inside.as_ref().is_some_and(|inside| inside["look"] == "memory") => ("메모리와 스레드를 읽습니다. Java는 큰 객체, GC, 잠금도 읽으며 힙 크기에 따라 잠시 멈출 수 있습니다", "Reads the memory and the threads. For Java also the large objects, garbage collection and locks, which may pause it for a moment depending on its heap"),
                _ if inside.as_ref().is_some_and(|inside| inside["look"] == "reach") => ("대상에 실제로 연결해 봅니다. 데이터는 보내지 않습니다. 같은 주소에 연결하는 다른 프로그램도 주소와 시각까지 보입니다", "Really connects to the target. No data is sent. Connections of other programs to the same address are seen too, but never what they send"),
                "Virtual Machine Contributor" if inside.is_some() => ("VM 안에서 디스크, 메모리, 서비스, 최근 오류를 읽는 명령을 한 번 실행합니다", "Runs read-only commands once inside the VM: disks, memory, services and the last errors"),
                "Virtual Machine Contributor" => ("VM이 켜질 때 남긴 마지막 기록을 읽습니다", "Reads the last record that the VM wrote while it started"),
                "Website Contributor" => ("운영과 스테이징에서 서로 다른 앱 설정의 이름을 읽습니다. 값은 보여 주지 않습니다", "Reads the names of the app settings that differ between production and a slot. No value is shown"),
                _ => ("Azure가 직접 확인한 네트워크 상태와 이유를 읽습니다", "Reads the network state that Azure itself checked, with the reason")
            })
        }));
    }
    if role == DATA_EXPLORER_ROLE && is_scope(scope) && is_uuid(principal) {
        // The cluster keeps its own list of readers, so no row of the plan can give this.
        let parts: Vec<&str> = scope.split('/').collect();
        let (group, cluster) = (parts.get(4)?, parts.get(8)?);
        let kind = if one["is_person"] == true { "User" } else { "App" };
        return Some(json!({
            "key": null, "role": role, "scope": scope, "place": place_name(scope, names), "account": own_account(principal, snapshot, design).map(|(name, _)| name),
            "is_person": one["is_person"], "lendable": false, "settling": false,
            "effect": pair(("이 Data Explorer 클러스터의 데이터를 읽습니다", "Reads the data of this Data Explorer cluster")),
            "command": format!("az kusto cluster-principal-assignment create --subscription {} --resource-group {group} --cluster-name {cluster} --principal-assignment-name fdai-reader --principal-id {principal} --principal-type {kind} --role {role}", parts.get(2)?)
        }));
    }
    let id = asked_role(one)?;
    if !is_scope(scope) || !is_uuid(principal) {
        return None;
    }
    let path = format!("{scope}{SUFFIX}/{}", assignment_name(principal, id, scope));
    let row = plan.grants.iter().find(|g| g["parts"].as_array().into_iter().flatten().any(|p| p["path"].as_str().is_some_and(|p| p.eq_ignore_ascii_case(&path))));
    let own = own_account(principal, snapshot, design);
    Some(json!({
        "key": row.map(|r| &r["key"]), "role": role, "scope": scope, "place": place_name(scope, names), "effect": pair(effect(ASKED, role, if one["for_change"] == true { CHANGERS[0] } else { "core" })), "for_change": one["for_change"] == true,
        "account": own.map(|(name, _)| name), "is_person": one["is_person"], "lendable": one["lendable"],
        // An identity of FDAI without a row has the role already: Azure needs some minutes to apply it.
        "settling": row.is_none() && own.is_some(),
        "command": format!("az role assignment create --assignee-object-id {principal} --role \"{role}\" --scope \"{scope}\"")
    }))
}

pub(super) fn pending_setting() -> String {
    std::env::var(ENV).unwrap_or_default()
}

/// The query of an allowed request. A permission is given only as planned, and only a planned one is deleted.
pub(super) fn allowed(targets: &[Value], method: &str, path: &str, query: &str, body: &Value) -> Option<String> {
    let own = format!("api-version={API}");
    targets.iter().find_map(|t| {
        if method == "GET" && t["own_rights"] == path {
            return Some(own.clone());
        }
        if method == "GET" && t["own_eligible"] == path && t["own_eligible_query"] == query {
            return Some(query.to_string());
        }
        t["parts"].as_array()?.iter().find_map(|part| {
            let asks_for_a_time = |base: &str| path.strip_prefix(base).and_then(|rest| rest.strip_prefix('/')).is_some_and(is_uuid);
            if part["timed_path"].as_str().is_some_and(asks_for_a_time) {
                let ok = method == "PUT" && t["change"] == "grant" && is_timed_body(&part["timed_body"], body);
                return ok.then(|| format!("api-version={TIMED_API}"));
            }
            if part["path"] == path {
                let ok = match method {
                    "GET" => true,
                    "PUT" => t["change"] == "grant" && part["body"] == *body,
                    "DELETE" => t["change"] == "revoke" && t["blocked"] != true,
                    _ => false,
                };
                return ok.then(|| own.clone());
            }
            (method == "GET" && part["list_path"] == path && part["list_query"] == query).then(|| query.to_string())
        })
    })
}

/// What the record holds about the rows with these keys, or `None` when one is not in the plan.
pub(super) fn described(targets: &[Value], before: &Value, keys: &[&str]) -> Option<Vec<Value>> {
    let earlier = before["asked"].as_array().map(Vec::as_slice).unwrap_or_default();
    keys.iter()
        .map(|key| {
            let row = targets.iter().chain(earlier).find(|t| t["key"] == *key)?;
            let principals: Vec<&Value> = match row["principals"].as_array() {
                Some(known) => known.iter().collect(),
                None => row["parts"].as_array()?.iter().map(|p| &p["principal"]).collect(),
            };
            Some(json!({ "key": key, "change": row["change"], "name": row["name"], "component": row["component"], "role": row["role"],
                "role_id": row["role_id"], "scope": row["scope"], "once_hours": row["once_hours"], "principals": principals }))
        })
        .collect()
}

/// The rows with the time that the person chose. `reminds` means that Azure does not end the role by itself.
pub(super) fn with_times(mut rows: Vec<Value>, times: &[(Option<u64>, bool)], at_ms: u64) -> Option<Vec<Value>> {
    for (row, (hours, reminds)) in rows.iter_mut().zip(times) {
        let Some(hours) = hours else { continue };
        let once = row["once_hours"].as_u64() == Some(*hours) && *reminds;
        if row["change"] != "grant" || !(once || HOURS.contains(hours)) {
            return None;
        }
        row["once"] = json!(once);
        row["hours"] = json!(hours);
        row["until_ms"] = json!(at_ms + hours * 3_600_000);
        row["reminds"] = json!(reminds);
    }
    Some(rows)
}

/// The last step of each permission after this one.
pub(super) fn steps_after(before: &Value, phase: &str, done: &[Value], at_ms: u64) -> Map<String, Value> {
    let mut steps = before["steps"].as_object().cloned().unwrap_or_default();
    if !["applied", "undone"].contains(&phase) {
        return steps;
    }
    for row in done {
        let text = |key: &str| row[key].as_str().unwrap_or_default();
        for principal in row["principals"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let mut step = json!({ "state": if text("change") == "grant" { "granted" } else { "revoked" }, "principal": principal, "name": row["name"],
                "component": row["component"], "role": row["role"], "scope": row["scope"], "at_ms": at_ms });
            for key in ["until_ms", "reminds", "once"].iter().filter(|key| !row[**key].is_null()) {
                step[*key] = row[*key].clone();
            }
            steps.insert(part_key(principal, text("role_id"), text("scope")), step);
        }
    }
    while steps.len() > 1000 {
        let Some(oldest) = steps.iter().min_by_key(|(_, s)| s["at_ms"].as_u64()).map(|(k, _)| k.clone()) else { break };
        steps.remove(&oldest);
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUB: &str = "/subscriptions/00000000-0000-0000-0000-000000000001";
    const AGENT: &str = "00000000-0000-0000-0000-0000000000a1";
    const CONSOLE: &str = "00000000-0000-0000-0000-0000000000c1";

    fn encoded(rows: &Value) -> String {
        base64::engine::general_purpose::URL_SAFE.encode(rows.to_string())
    }

    fn assigned(principal: &str, role: &str, id: &str, scope: &str, n: u8) -> ObservedRoleAssignment {
        ObservedRoleAssignment {
            principal_id: principal.into(),
            role_name: role.into(),
            role_definition_id: format!("/providers/Microsoft.Authorization/RoleDefinitions/{id}"),
            scope: scope.into(),
            name: format!("00000000-0000-0000-0000-0000000001{n:02}"),
            ..Default::default()
        }
    }

    fn keys(rows: &[Value]) -> Vec<(&str, &str)> {
        rows.iter().map(|r| (r["reason"].as_str().unwrap(), r["role"].as_str().unwrap())).collect()
    }

    #[test]
    fn missing_permissions_disappear_when_azure_or_a_step_here_has_them() {
        let rows = json!([
            { "c": "console", "n": "id-console", "p": CONSOLE, "r": "Log Analytics Reader", "s": SUB, "w": "console-logs" },
            { "c": "readers", "n": "id-reader", "p": format!("{AGENT},{CONSOLE}"), "r": "Group member", "s": "/groups/00000000-0000-0000-0000-0000000000b1", "w": "observe-fast" },
            { "c": "core", "n": "id-core", "p": AGENT, "r": "Owner", "s": SUB, "w": "observe" },
            { "c": "core", "n": "id-core", "p": AGENT, "r": "Reader", "s": "/subscriptions/../x", "w": "observe" }
        ]);
        let mut snapshot = LiveRbacSnapshot::default();
        let before = plan(&encoded(&rows), &snapshot, &Value::Null, &Map::new());
        assert_eq!(keys(&before.grants), [("pending", "Log Analytics Reader")]);
        assert_eq!(before.by_hand.len(), 3, "Owner and a broken scope get no button");
        assert!(before.by_hand[0]["command"].as_str().unwrap().contains("az ad group member add"));
        assert!(!before.by_hand[1]["command"].as_str().unwrap().contains("Owner"));

        // A permission on the management group or on the subscription above is enough.
        snapshot.role_assignments = vec![assigned(CONSOLE, "Log Analytics Reader", ROLES[3].1, SUB, 1)];
        assert!(plan(&encoded(&rows), &snapshot, &Value::Null, &Map::new()).grants.is_empty());

        let done = described(&before.targets(), &Value::Null, &[before.grants[0]["key"].as_str().unwrap()]).unwrap();
        let steps = steps_after(&Value::Null, "applied", &done, 5);
        assert!(plan(&encoded(&rows), &LiveRbacSnapshot::default(), &Value::Null, &steps).grants.is_empty());
        assert!(steps_after(&Value::Null, "started", &done, 5).is_empty());
        assert_eq!(part_key("A", "b", "/resourceGroups/x"), part_key("a", "B", "/resourcegroups/x"));
        assert!(plan("not base64 {", &snapshot, &Value::Null, &Map::new()).grants.is_empty());
    }

    #[test]
    fn a_right_that_a_question_needed_can_be_given_to_an_own_identity_only() {
        let cluster = format!("{SUB}/resourceGroups/rg-a/providers/Microsoft.ContainerService/managedClusters/aks-a");
        let ask = |principal: &str, role: &str, at: u64| json!({ "principal": principal, "role": role, "scope": cluster, "at_ms": at });
        let snapshot = LiveRbacSnapshot {
            identities: vec![super::super::super::part8_deployment_identities::ObservedManagedIdentity { name: "id-core".into(), principal_id: AGENT.into(), ..Default::default() }],
            ..Default::default()
        };
        let cluster_reader = "Azure Kubernetes Service RBAC Reader";
        let offer = |asked: &[Value], steps: &Map<String, Value>| {
            let mut out = Access::default();
            add_asked(&mut out, &snapshot, &Value::Null, steps, asked);
            out
        };
        let asked = [ask(AGENT, cluster_reader, 1), ask(AGENT, cluster_reader, 1), ask(CONSOLE, cluster_reader, 1), ask(AGENT, "Owner", 1)];
        let plan = offer(&asked, &Map::new());
        assert_eq!(keys(&plan.grants), [("asked", cluster_reader)], "a stranger and a role outside of the list get nothing");
        let need = |one: &Value, plan: &Access| need_for_chat(one, plan, &snapshot, &Value::Null, &Value::Null);
        let shown = need(&asked[0], &plan).unwrap();
        assert_eq!((&shown["key"], &shown["account"], &shown["settling"]), (&plan.grants[0]["key"], &json!("id-core"), &json!(false)));
        let stranger = need(&asked[2], &plan).unwrap();
        assert!(stranger["key"].is_null() && stranger["account"].is_null() && stranger["command"].as_str().unwrap().contains(CONSOLE));

        // A role that could also change networks is never offered, also not as a command for an administrator.
        let verdict = json!({ "principal": AGENT, "role": "Network Contributor", "scope": format!("{SUB}/resourceGroups/rg-net"), "lendable": true, "only_lent": true });
        assert!(offer(&[verdict.clone()], &Map::new()).grants.is_empty());
        let shown = need(&verdict, &plan).unwrap();
        assert!(shown["key"].is_null() && shown.get("command").is_none() && shown["settling"] == false && shown["lendable"] == true && shown["only_lent"] == true && shown["inside"].is_null());

        // Inside a machine the person sees the commands first. Data Explorer keeps its own readers, so an administrator gets a command.
        let machine = json!({ "principal": AGENT, "role": "Virtual Machine Contributor", "scope": format!("{SUB}/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-a"), "lendable": true, "only_lent": true, "detail": { "windows": false, "service": "nginx" } });
        let shown = need(&machine, &plan).unwrap();
        assert!(shown["inside"]["target"] == machine["scope"] && shown["inside"]["commands"].as_str().unwrap().contains("systemctl show 'nginx'"));
        let explorer = json!({ "principal": AGENT, "role": DATA_EXPLORER_ROLE, "scope": format!("{SUB}/resourceGroups/rg-a/providers/Microsoft.Kusto/clusters/adx"), "lendable": true });
        assert!(offer(&[explorer.clone()], &Map::new()).grants.is_empty());
        let shown = need(&explorer, &plan).unwrap();
        let command = shown["command"].as_str().unwrap();
        assert!(shown["key"].is_null() && shown["lendable"] == false && command.contains("--cluster-name adx ") && command.contains("--principal-type App"), "{command}");

        // The identity that carries out changes gets such a role for the one resource of an order, and no other identity does.
        let change = |principal: &str, role: &str, scope: &str| json!({ "principal": principal, "role": role, "scope": scope, "at_ms": 1, "for_change": true });
        let executor = json!({ "identities": [{ "entry_id": "isolated-executor", "observed_instances": [{ "principal_id": CONSOLE, "name": "id-executor" }] }] });
        let vm = format!("{SUB}/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-a");
        let give = |one: Value| {
            let mut out = Access::default();
            add_asked(&mut out, &snapshot, &executor, &Map::new(), &[one]);
            out
        };
        let role = "Virtual Machine Contributor";
        let offered = give(change(CONSOLE, role, &vm));
        let shown = need_for_chat(&change(CONSOLE, role, &vm), &offered, &snapshot, &executor, &Value::Null).unwrap();
        assert_eq!((&shown["key"], &shown["for_change"], offered.grants[0]["role"].as_str()), (&offered.grants[0]["key"], &json!(true), Some(role)));
        // Given for one change only, it can be taken back at once, and the Owners are told when nobody did.
        let row = &offered.grants[0];
        assert_eq!((row["once_hours"].as_u64(), plan.grants[0]["once_hours"].as_u64()), (Some(ONCE_HOURS), None));
        let rows = described(&offered.targets(), &Value::Null, &[row["key"].as_str().unwrap()]).unwrap();
        assert!(with_times(rows.clone(), &[(Some(ONCE_HOURS), false)], 0).is_none() && with_times(rows.clone(), &[(Some(5), true)], 0).is_none());
        let rows = with_times(rows, &[(Some(ONCE_HOURS), true)], super::super::now_ms()).unwrap();
        let given = steps_after(&Value::Null, "applied", &rows, super::super::now_ms());
        let back = super::plan("", &snapshot, &Value::Null, &given);
        assert_eq!((back.revokes.len(), &back.revokes[0]["reason"], &back.revokes[0]["parts"][0]["path"]), (1, &json!("once"), &row["parts"][0]["path"]));
        assert!(allowed(&back.targets(), "DELETE", row["parts"][0]["path"].as_str().unwrap(), "", &Value::Null).is_some());
        let taken = described(&back.targets(), &Value::Null, &[back.revokes[0]["key"].as_str().unwrap()]).unwrap();
        let gone = steps_after(&json!({ "steps": given }), "undone", &taken, 1);
        assert!(gone.len() == 1 && super::plan("", &snapshot, &Value::Null, &gone).revokes.is_empty());

        let mut read = change(CONSOLE, role, &vm);
        read["for_change"] = json!(false);
        for refused in [read, change(AGENT, role, &vm), change(CONSOLE, "Contributor", &vm), change(CONSOLE, "User Access Administrator", &vm), change(CONSOLE, role, &format!("{SUB}/resourceGroups/rg-a"))] {
            assert!(give(refused.clone()).grants.is_empty(), "{refused}");
        }

        // Azure needs some minutes after it was given. A refusal much later means that it is gone.
        let done = described(&plan.targets(), &Value::Null, &[plan.grants[0]["key"].as_str().unwrap()]).unwrap();
        let steps = steps_after(&Value::Null, "applied", &done, 1_000);
        let soon = offer(&[ask(AGENT, cluster_reader, 2_000)], &steps);
        assert!(soon.grants.is_empty() && need(&asked[0], &soon).unwrap()["settling"] == true);
        assert_eq!(offer(&[ask(AGENT, cluster_reader, 2_000 + SETTLES_AFTER_MS)], &steps).grants.len(), 1);
    }

    #[test]
    fn contributor_of_an_agent_goes_only_after_the_narrow_roles() {
        let group = format!("{SUB}/resourceGroups/rg-fdai");
        let registry = format!("{group}/providers/Microsoft.ContainerRegistry/registries/acr");
        let mut snapshot = LiveRbacSnapshot {
            role_assignments: vec![
                assigned(AGENT, "Contributor", "b24988ac-6180-42a0-ab88-20f7382dd24c", &group, 1),
                assigned(AGENT, "AcrPull", ROLES[5].1, &registry, 2),
                assigned(CONSOLE, "Reader", ROLES[0].1, SUB, 3),
                assigned(CONSOLE, "Cognitive Services OpenAI Contributor", ROLES[9].1, &registry, 4),
            ],
            ..Default::default()
        };
        let design = json!({ "identities": [
            { "entry_id": "installed-agent", "installation": "rg-fdai", "observed_instances": [{ "name": "id-agent", "principal_id": AGENT }],
              "unexpected_roles": [{ "role_name": "Contributor", "scope": group }], "expected_roles": [{ "role_name": "AcrPull", "optional_flag": null }] },
            { "entry_id": "installed-core", "installation": "rg-fdai", "observed_instances": [{ "name": "id-core", "principal_id": "x" }] },
            { "entry_id": "installed-console", "installation": "rg-fdai", "observed_instances": [{ "name": "id-console", "principal_id": CONSOLE }],
              "unexpected_roles": [{ "role_name": "Reader", "scope": SUB }],
              "expected_roles": [{ "role_name": "Cognitive Services OpenAI Contributor", "optional_flag": "openai_models", "purpose_ko": "모델", "purpose_en": "models" }] }
        ] });
        let first = plan("", &snapshot, &design, &Map::new());
        assert_eq!(first.grants.len(), 4);
        assert_eq!(first.grants[2]["scope"], format!("{group}/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-core"));
        assert_eq!(keys(&first.revokes), [("narrow", "Contributor"), ("extra", "Reader"), ("optional", "Cognitive Services OpenAI Contributor")]);
        assert_eq!(first.revokes[0]["blocked"], true);
        let targets = first.targets();
        let delete = |t: &[Value], row: &Value| allowed(t, "DELETE", row["parts"][0]["path"].as_str().unwrap(), "", &Value::Null).is_some();
        assert!(!delete(&targets, &first.revokes[0]) && delete(&targets, &first.revokes[1]));

        for (n, grant) in first.grants.iter().enumerate() {
            let role = (grant["role"].as_str().unwrap(), grant["role_id"].as_str().unwrap());
            snapshot.role_assignments.push(assigned(AGENT, role.0, role.1, grant["scope"].as_str().unwrap(), 10 + n as u8));
        }
        let second = plan("", &snapshot, &design, &Map::new());
        assert!(second.grants.is_empty());
        assert_eq!(second.revokes[0]["blocked"], false);

        // What was taken back is offered again, and is no longer in the list of what can be taken back.
        let reader = second.revokes.iter().find(|r| r["role"] == "Reader").unwrap();
        let done = described(&second.targets(), &Value::Null, &[reader["key"].as_str().unwrap()]).unwrap();
        let steps = steps_after(&Value::Null, "undone", &done, 7);
        let third = plan("", &snapshot, &design, &steps);
        assert_eq!(keys(&third.grants), [("taken", "Reader")]);
        assert!(!keys(&third.revokes).contains(&("extra", "Reader")));

        // The installer may want the same permission. There is still one row, and it is a choice.
        let wanted = json!([{ "c": "console", "n": "id-console", "p": CONSOLE, "r": "Reader", "s": SUB.to_uppercase().replace("SUBSCRIPTIONS", "subscriptions"), "w": "observe" }]);
        assert_eq!(keys(&plan(&encoded(&wanted), &snapshot, &design, &steps).grants), [("taken", "Reader")]);
    }

    #[test]
    fn an_older_installation_gets_the_missing_permissions_from_the_comparison() {
        const CORE: &str = "00000000-0000-0000-0000-0000000000d1";
        let place = "scope-a/resource-group/rg-fdai";
        let group = format!("{SUB}/resourceGroups/rg-fdai");
        let secret = format!("{group}/providers/Microsoft.KeyVault/vaults/kv/secrets/db");
        let registry = format!("{group}/providers/Microsoft.ContainerRegistry/registries/acr");
        let instance = |principal: &str, name: &str| json!([{ "name": name, "principal_id": principal, "resource_id": format!("{place}/providers/x/{name}") }]);
        let role = |name: &str, kind: &str| json!({ "role_name": name, "scope_kind": kind, "optional_flag": null, "purpose_ko": "일", "purpose_en": "work" });
        let mut design = json!({ "identities": [
            { "id": "installed-core", "entry_id": "installed-core", "observed_instances": instance(CORE, "id-core"), "missing_required_roles": ["Security Reader"],
              "expected_roles": [role("Reader", "watched_scope"), role("Security Reader", "watched_scope")] },
            { "id": "installed-console", "entry_id": "installed-console", "observed_instances": instance(CONSOLE, "id-console"),
              "missing_required_roles": ["AcrPull", "Key Vault Secrets User"], "missing_secrets": [{ "principal_id": CONSOLE, "name": "id-console", "scope": secret }],
              "expected_roles": [role("AcrPull", "container_registry"), role("Key Vault Secrets User", "key_vault_secret"), { "role_name": "Logic App Contributor", "optional_flag": "mail" }] }
        ] });
        let mut snapshot = LiveRbacSnapshot {
            role_assignments: vec![
                assigned(CORE, "Reader", ROLES[0].1, SUB, 1),
                assigned(CORE, "Log Analytics Reader", ROLES[3].1, &format!("{SUB}/resourceGroups/rg-logs"), 2),
                assigned(CORE, "AcrPull", ROLES[5].1, &registry, 3),
                assigned(CORE, "AcrPull", ROLES[5].1, &registry.replace("rg-fdai", "rg-release"), 4),
            ],
            ..Default::default()
        };
        let first = plan("", &snapshot, &design, &Map::new());
        let scopes: Vec<(&str, &str, &str)> = first.grants.iter().map(|g| (g["reason"].as_str().unwrap(), g["role"].as_str().unwrap(), g["scope"].as_str().unwrap())).collect();
        assert_eq!(scopes, [("design", "Security Reader", SUB), ("design", "AcrPull", registry.as_str()), ("design", "Key Vault Secrets User", secret.as_str())]);
        assert!(first.by_hand.is_empty());
        assert_eq!(first.grants[0]["effect"]["ko"], "지금 못 하는 일: 일");

        // What the installer listed or what was given here does not come twice.
        let listed = json!([{ "c": "core", "n": "id-core", "p": CORE, "r": "Security Reader", "s": SUB, "w": "observe-more" }]);
        assert_eq!(keys(&plan(&encoded(&listed), &snapshot, &design, &Map::new()).grants), [("pending", "Security Reader"), ("design", "AcrPull"), ("design", "Key Vault Secrets User")]);
        let done = described(&first.targets(), &Value::Null, &[first.grants[2]["key"].as_str().unwrap()]).unwrap();
        let after = plan("", &snapshot, &design, &steps_after(&Value::Null, "applied", &done, 5));
        assert_eq!(keys(&after.grants), [("design", "Security Reader"), ("design", "AcrPull")]);
        assert!(after.by_hand.is_empty());

        // An installation that watches only its own resource group gets the permission there.
        let mut limited = LiveRbacSnapshot { role_assignments: vec![assigned(CORE, "Reader", ROLES[0].1, &group, 1)], ..Default::default() };
        assert_eq!(plan("", &limited, &design, &Map::new()).grants[0]["scope"], group);
        limited.role_assignments[0].scope = format!("{SUB}/resourceGroups/rg-logs");
        assert!(!keys(&plan("", &limited, &design, &Map::new()).grants).contains(&("design", "Security Reader")));

        // Without a sure scope there is a row, but no button and no invented command.
        design["identities"][1]["missing_secrets"] = json!([]);
        snapshot.role_assignments.clear();
        let unsure = plan("", &snapshot, &design, &Map::new()).named(&Value::Null);
        assert!(unsure.grants.is_empty());
        assert_eq!(keys(&unsure.by_hand), [("design", "Security Reader"), ("design", "AcrPull"), ("design", "Key Vault Secrets User")]);
        assert_eq!((&unsure.by_hand[2]["place"]["en"], &unsure.by_hand[2]["command"]), (&json!("Secrets in Key Vault"), &json!("")));

        // One of two watched subscriptions lacks a role.
        design["identities"][0]["missing_required_roles"] = json!(["Security Reader (sub:00000000)"]);
        design["identities"][0]["partial_subscription_gaps"] = json!([{ "subscription_id": "00000000-0000-0000-0000-000000000001", "missing_roles": ["Security Reader"] }]);
        assert_eq!(plan("", &snapshot, &design, &Map::new()).grants[0]["scope"], SUB);
    }

    #[test]
    fn a_registry_with_running_images_is_offered_to_the_one_console() {
        let registry = format!("{SUB}/resourceGroups/rg-shop/providers/Microsoft.ContainerRegistry/registries/shop");
        let console = json!({ "entry_id": "installed-console", "observed_instances": [{ "name": "id-console", "principal_id": CONSOLE }] });
        let mut design = json!({ "identities": [console], "image_registries": [registry] });
        let first = plan("", &LiveRbacSnapshot::default(), &design, &Map::new());
        assert_eq!(keys(&first.grants), [("images", "AcrPull")]);
        assert_eq!(first.grants[0]["scope"], registry);
        assert!(first.grants[0]["effect"]["en"].as_str().unwrap().contains("not checked for vulnerabilities"));
        let done = described(&first.targets(), &Value::Null, &[first.grants[0]["key"].as_str().unwrap()]).unwrap();
        assert!(plan("", &LiveRbacSnapshot::default(), &design, &steps_after(&Value::Null, "applied", &done, 5)).grants.is_empty());
        design["identities"] = json!([console, console]);
        assert!(plan("", &LiveRbacSnapshot::default(), &design, &Map::new()).grants.is_empty());
    }

    #[test]
    fn only_the_planned_requests_pass() {
        let rows = json!([{ "c": "core", "n": "id-core", "p": AGENT, "r": "Reader", "s": SUB, "w": "observe" }]);
        let targets = plan(&encoded(&rows), &LiveRbacSnapshot::default(), &Value::Null, &Map::new()).targets();
        let part = &targets[0]["parts"][0];
        let (path, body) = (part["path"].as_str().unwrap(), &part["body"]);
        let (list, query) = (part["list_path"].as_str().unwrap(), part["list_query"].as_str().unwrap());
        assert!(is_uuid(path.rsplit('/').next().unwrap()));
        assert_eq!(allowed(&targets, "PUT", path, "", body).as_deref(), Some("api-version=2022-04-01"));
        assert_eq!(allowed(&targets, "GET", list, query, &Value::Null).as_deref(), Some(query));
        // The rights of the person who signs in are only read.
        let (own, later) = (format!("{SUB}{OWN_RIGHTS}"), format!("{SUB}{OWN_ELIGIBLE}"));
        assert_eq!(allowed(&targets, "GET", &own, "", &Value::Null).as_deref(), Some("api-version=2022-04-01"));
        assert_eq!(allowed(&targets, "GET", &later, OWN_ELIGIBLE_QUERY, &Value::Null).as_deref(), Some(OWN_ELIGIBLE_QUERY));
        assert_eq!(allowed(&targets, "GET", &later, "", &Value::Null), None);
        assert_eq!(allowed(&targets, "PUT", &own, "", &Value::Null), None);
        let mut owner = body.clone();
        owner["properties"]["roleDefinitionId"] = json!("/providers/Microsoft.Authorization/roleDefinitions/8e3af657-a8ff-443c-a75c-2fe8c4bcb635");
        let mut other = body.clone();
        other["properties"]["principalId"] = json!(CONSOLE);
        for (method, path, query, body) in [
            ("PUT", path, "", &owner),
            ("PUT", path, "", &other),
            ("PUT", &path.replace("0001/", "0002/"), "", body),
            ("DELETE", path, "", &Value::Null),
            ("GET", list, "api-version=2022-04-01", &Value::Null),
            ("GET", SUB, "", &Value::Null),
        ] {
            assert_eq!(allowed(&targets, method, path, query, body), None, "{method} {path}");
        }
        assert!(ROLES.iter().all(|(name, id)| is_uuid(id) && !name.contains("Administrator") && *name != "Contributor" && *name != "Owner"));
    }

    #[test]
    fn a_role_for_a_time_ends_and_is_not_missing_until_a_question_needs_it_again() {
        let role = "Log Analytics Reader";
        let snapshot = LiveRbacSnapshot {
            identities: vec![super::super::super::part8_deployment_identities::ObservedManagedIdentity { name: "id-core".into(), principal_id: AGENT.into(), ..Default::default() }],
            ..Default::default()
        };
        let ask = |at: u64| json!({ "principal": AGENT, "role": role, "scope": SUB, "at_ms": at });
        let offer = |asked: &[Value], steps: &Map<String, Value>| {
            let mut out = Access::default();
            add_asked(&mut out, &snapshot, &Value::Null, steps, asked);
            out
        };
        let plan = offer(&[ask(1)], &Map::new());
        let targets = plan.targets();
        let part = &targets[0]["parts"][0];
        let mut body = part["timed_body"].clone();
        let path = format!("{}/00000000-0000-0000-0000-0000000000f1", part["timed_path"].as_str().unwrap());
        for (duration, method, passes) in [("PT8H", "PUT", true), ("PT168H", "PUT", true), ("PT9H", "PUT", false), ("", "PUT", false), ("PT8H", "DELETE", false)] {
            body["properties"]["scheduleInfo"]["expiration"]["duration"] = json!(duration);
            assert_eq!(allowed(&targets, method, &path, "", &body).as_deref(), passes.then_some("api-version=2020-10-01"), "{method} {duration}");
        }
        body["properties"]["scheduleInfo"]["expiration"] = json!({ "type": "NoExpiration" });
        assert_eq!(allowed(&targets, "PUT", &path, "", &body), None);

        let done = described(&targets, &Value::Null, &[targets[0]["key"].as_str().unwrap()]).unwrap();
        assert!(with_times(done.clone(), &[(Some(9), false)], 1_000).is_none());
        let now = super::super::now_ms();
        let started = now - 8 * 3_600_000 - 1_000;
        let after = |at: u64, reminds: bool| steps_after(&Value::Null, "applied", &with_times(done.clone(), &[(Some(8), reminds)], at).unwrap(), at);
        assert!(offer(&[ask(now)], &after(now, false)).grants.is_empty(), "it is there now");
        assert!(offer(&[ask(started)], &after(started, false)).grants.is_empty(), "it ended as planned");
        assert_eq!(offer(&[ask(now)], &after(started, false)).grants.len(), 1);

        // Without the function of Azure that ends it, the role is still there and is offered to be taken back.
        let held = LiveRbacSnapshot { role_assignments: vec![assigned(AGENT, role, role_id(role).unwrap(), SUB, 1)], ..Default::default() };
        let design = json!({ "identities": [{ "entry_id": "installed-core", "observed_instances": [{ "principal_id": AGENT, "name": "id-core" }], "unexpected_roles": [{ "role_name": role, "scope": SUB }] }] });
        let reasons = |steps: &Map<String, Value>| super::plan("", &held, &design, steps).revokes.iter().map(|r| r["reason"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!((reasons(&after(started, true)), reasons(&after(now, true)), reasons(&Map::new())), (vec!["over".into()], vec!["console".into()], vec!["extra".into()]));

        // A role of the design that came back for good after the end of its time stays.
        let needed = json!({ "identities": [{ "entry_id": "installed-core", "observed_instances": [{ "principal_id": AGENT, "name": "id-core" }], "expected_roles": [{ "role_name": role }] }] });
        let given = |at: &str| {
            let held = LiveRbacSnapshot { role_assignments: vec![ObservedRoleAssignment { created_on: at.into(), ..assigned(AGENT, role, role_id(role).unwrap(), SUB, 1) }], ..Default::default() };
            super::plan("", &held, &needed, &after(started, true)).revokes.iter().map(|r| r["reason"].as_str().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!((given("2099-01-01T00:00:00.1234567Z"), given(""), given("2026-01-01T00:00:00Z")), (vec![], vec![], vec![String::from("over")]));
    }

    #[test]
    fn a_scope_is_a_whole_azure_id() {
        for good in [SUB, &format!("{SUB}/resourceGroups/rg"), "/providers/Microsoft.Management/managementGroups/root", &format!("{SUB}/resourceGroups/rg/providers/Microsoft.KeyVault/vaults/kv/secrets/s")] {
            assert!(is_scope(good), "{good}");
        }
        for bad in ["", "/", "/subscriptions/x", &format!("{SUB}/resourceGroups"), &format!("{SUB}/resourceGroups/a b"), &format!("{SUB}?x=1"), "/providers/Microsoft.Management/managementGroups"] {
            assert!(!is_scope(bad), "{bad}");
        }
        let names = json!({ "subscriptions": [{ "id": "00000000-0000-0000-0000-000000000001", "name": "Production" }] });
        assert_eq!(place_name(SUB, &names)["en"], "Subscription Production");
        assert_eq!(place_name("/providers/Microsoft.Management/managementGroups/root", &names)["en"], "Management group root");
        assert_eq!(place_name(&format!("{SUB}/resourceGroups/rg"), &names)["ko"], "리소스 그룹 rg");
        assert!(covers(SUB, &format!("{SUB}/resourceGroups/rg")) && !covers(&format!("{SUB}/resourceGroups/rg"), &format!("{SUB}/resourceGroups/rg2")));
    }
}
