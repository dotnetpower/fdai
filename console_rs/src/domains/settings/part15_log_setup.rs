// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Turning on the logs that detection needs. An administrator signs in to Microsoft in their own
//! browser, and the browser asks Azure for the change with that sign-in. The Console never gets
//! the sign-in: it says what to change, and records who changed it.
//!
//! A Console on the person's own computer has no sign-in app, so there it passes the same few
//! requests on with the Azure CLI sign-in of that computer.

use super::*;
use crate::domains::governance::validate_same_origin_mutation;
use crate::mutation_auth::{verify_mutation_actor, MutationActor, MutationAuthPolicy};
use axum::{extract::Path as UrlPath, response::Html};
use std::collections::HashMap;
use fdai_contracts::runtime_settings::{self, is_deployed_venue};
use fdai_http_runtime::model_provisioning::AzureAuthMode;
use fdai_http_runtime::monitoring_settings::azure_setting_change_sql;

#[path = "part15b_budget_setup.rs"]
mod budget;
#[path = "part15c_defender_setup.rs"]
mod defender;
#[path = "part15d_policy_setup.rs"]
mod policy;
#[path = "part15e_access_setup.rs"]
mod access;
#[path = "part15f_software_check.rs"]
mod software;
#[path = "part15g_disk_copy.rs"]
mod disk_copy;
#[path = "part15h_access_requests.rs"]
mod access_requests;
pub(crate) use access_requests::access_rows;
#[path = "part15i_subscription_rights.rs"]
mod subscription_rights;

/// Core keeps the Defender plans of the monitored subscriptions in this row.
const DEFENDER_PLANS_KEY: &str = "runtime:defender-plans";

const ARM: &str = "https://management.azure.com";
const ENTRA_PATH: &str = "/providers/microsoft.aadiam/diagnosticSettings";
const ENTRA_API: &str = "2017-04-01";
const RESOURCE_API: &str = "2021-05-01-preview";
const RESOURCE_SUFFIX: &str = "/providers/Microsoft.Insights/diagnosticSettings";
/// Flow logs live under the Network Watcher of a region, and need a storage account in that region.
const NETWORK_API: &str = "2024-05-01";
const STORAGE_API: &str = "2023-05-01";
const METRICS_API: &str = "2023-10-01";
const METRICS_SUFFIX: &str = "/providers/Microsoft.Insights/metrics";
const USAGE_DAYS: u32 = 7;
/// Size of one record of a flow log, which holds about one record a minute for each open connection.
const FLOW_RECORD_BYTES: u32 = 130;
const MAX_MACHINES: usize = 60;
const NETWORK_KIND: &str = "microsoft.network/virtualnetworks";
const MAX_TARGETS: usize = 200;
const ASKED_ACCESS_KEY: &str = "settings:access-asked";
/// Written by Core in `azure_inventory_observer/lost_rights.rs`.
const LOST_ACCESS_KEY: &str = "runtime:azure-inventory:own-rights:v1";
const ASKED_ACCESS_KEPT_MS: u64 = 7 * 86_400_000;
const MAX_ANSWER_BYTES: usize = 1024 * 1024;
/// Core reads the workspaces of these settings.
const WORKSPACE_SETTINGS: [&str; 4] = [
    "FDAI_MANDATORY_WORKSPACE_IDS",
    "FDAI_MANDATORY_WORKSPACE_ID",
    "FDAI_MONITOR_WORKSPACE_ID",
    "FDAI_MONITOR_WORKSPACE_IDS",
];

/// `(name, categories, needed licence)`. Each group can be left out.
const ENTRA_GROUPS: [(&str, &[&str], &str); 3] = [
    ("audit", &["AuditLogs"], "free"),
    (
        "sign_in",
        &["SignInLogs", "NonInteractiveUserSignInLogs", "ServicePrincipalSignInLogs", "ManagedIdentitySignInLogs"],
        "p1",
    ),
    ("risk", &["RiskyUsers", "UserRiskEvents"], "p2"),
];
const RESOURCE_GROUPS: [(&str, &[&str], &str); 3] = [
    ("microsoft.web/sites", &["AppServiceHTTPLogs", "AppServiceAuditLogs"], "free"),
    ("microsoft.keyvault/vaults", &["AuditEvent"], "free"),
    ("microsoft.cognitiveservices/accounts", &["Audit", "RequestResponse"], "free"),
];

/// Every operation that the mandatory controls judge is in this one category.
const ACTIVITY_GROUPS: [(&str, &[&str], &str); 1] = [("subscription", &["Administrative"], "free")];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Activity,
    Entra,
    Resources,
    Flow,
    Budget,
    Defender,
    Policy,
    Access,
    Software,
}

impl Item {
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "activity" => Some(Self::Activity),
            "entra" => Some(Self::Entra),
            "resources" => Some(Self::Resources),
            "flow" => Some(Self::Flow),
            "budget" => Some(Self::Budget),
            "defender" => Some(Self::Defender),
            "policy" => Some(Self::Policy),
            "access" => Some(Self::Access),
            "software" => Some(Self::Software),
            _ => None,
        }
    }

    const fn as_str(self) -> &'static str {
        match self {
            Self::Activity => "activity",
            Self::Entra => "entra",
            Self::Resources => "resources",
            Self::Flow => "flow",
            Self::Budget => "budget",
            Self::Defender => "defender",
            Self::Policy => "policy",
            Self::Access => "access",
            Self::Software => "software",
        }
    }

    /// Every setting that FDAI makes starts with this, and it changes no other.
    const fn setting_name(self) -> &'static str {
        match self {
            Self::Activity => "fdai-activity-log",
            Self::Entra => "fdai-entra-logs",
            Self::Resources => "fdai-security-logs",
            Self::Flow => "fdai-flow",
            Self::Budget => budget::NAME,
            Self::Defender => defender::NAME,
            Self::Policy => policy::NAME,
            Self::Access => access::NAME,
            Self::Software => software::NAME,
        }
    }

    const fn api_version(self) -> &'static str {
        match self {
            Self::Entra => ENTRA_API,
            Self::Activity | Self::Resources => RESOURCE_API,
            Self::Flow => NETWORK_API,
            Self::Budget => budget::API,
            Self::Defender => defender::API,
            Self::Policy => policy::API,
            Self::Access => access::API,
            Self::Software => software::VM_API,
        }
    }

    fn groups(self) -> &'static [(&'static str, &'static [&'static str], &'static str)] {
        match self {
            Self::Activity => &ACTIVITY_GROUPS,
            Self::Entra => &ENTRA_GROUPS,
            Self::Resources => &RESOURCE_GROUPS,
            Self::Flow | Self::Budget | Self::Defender | Self::Policy | Self::Access | Self::Software => &[],
        }
    }

    /// A budget, a paid plan, a policy, a permission and a look into a machine are company decisions, so an Owner
    /// makes them. Azure decides about the log settings.
    const fn who_may_change(self) -> MutationAuthPolicy {
        match self {
            Self::Budget | Self::Defender | Self::Policy | Self::Access | Self::Software => crate::domains::governance::normal_work_routes::RECORDED_OWNER,
            _ => MutationAuthPolicy::recorded_person(),
        }
    }

    fn record_key(self) -> String {
        format!("settings:logs:{}", self.as_str())
    }
}

/// An Azure resource with its real ID.
#[derive(Clone, Debug, PartialEq)]
struct AzureResource {
    id: String,
    kind: String,
    name: String,
    customer_id: String,
    region: String,
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/setup/logs", get(page))
        .route("/api/v1/settings/defender-plans", get(defender_plans))
        .route("/api/v1/settings/access-gaps", get(access_gaps))
        .merge(access_requests::router())
        .route("/api/v1/settings/logs/{item}", get(plan))
        .route("/api/v1/settings/logs/{item}/azure", post(azure))
        .route("/api/v1/settings/logs/{item}/record", post(record))
        .route(
            "/api/v1/settings/logs/software/result",
            post(software::take_result).layer(axum::extract::DefaultBodyLimit::max(software::MAX_LISTING_BYTES)),
        )
}

async fn defender_report(state: &AppState) -> Result<Option<Value>, String> {
    let sql = format!("SELECT value::text FROM state_kv WHERE key = '{DEFENDER_PLANS_KEY}'");
    let found = state.db.query_single_readonly(&sql).await?;
    Ok(found.rows.first().and_then(|row| serde_json::from_str(&crate::db::cell_str(row, 0)).ok()))
}

/// The last step of every plan that somebody turned on or off here, one row for each subscription and plan.
async fn defender_records(state: &AppState) -> Result<Vec<Value>, String> {
    let sql = format!("SELECT value::text FROM state_kv WHERE starts_with(key, '{}') ORDER BY key LIMIT 5000", defender::RECORD_PREFIX);
    let found = state.db.query_readonly(&sql).await?;
    Ok(found.rows.iter().filter_map(|row| serde_json::from_str(&crate::db::cell_str(row, 0)).ok()).collect())
}

/// Which Defender for Cloud plans are on and what they cost, with the names of the subscriptions. Read only.
async fn defender_plans(State(state): State<AppState>) -> Response {
    let (report, names) = tokio::join!(defender_report(&state), crate::repos::overview::fetch_subscription_names(&state.db));
    let Ok(report) = report else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "defender_plans_not_read");
    };
    let names: serde_json::Map<String, Value> = names["subscriptions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((s["id"].as_str()?.to_ascii_lowercase(), json!(s["name"].as_str()?))))
        .collect();
    settings_json_response(StatusCode::OK, json!({ "report": report, "names": names }))
}

/// The last record of this item, `null` when there is none.
async fn last_record(state: &AppState, item: Item) -> Result<Value, String> {
    let key = item.record_key().replace('\'', "''");
    let found = state.db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{key}'")).await?;
    Ok(found.rows.first().and_then(|row| serde_json::from_str(&crate::db::cell_str(row, 0)).ok()).unwrap_or_default())
}

/// Permissions of the managed identities of FDAI that are missing or not needed. Without an inventory only
/// the list of the installer is known.
async fn access_plan(state: &AppState) -> Result<access::Access, String> {
    Ok(compared_access(state, &[]).await?.plan)
}

/// The plan with what it was made from: the inventory, the comparison and the names of the subscriptions.
struct Compared {
    plan: access::Access,
    snapshot: super::part8_deployment_identities::LiveRbacSnapshot,
    design: Value,
    names: Value,
    /// What FDAI can do in each subscription.
    subscriptions: Value,
    /// Whether the record of changes shows which rights nobody used. `None` when there is nothing to judge.
    use_is_known: Option<bool>,
}

/// Keeps what a question in the chat needed for a week, at most 50, each once.
fn asked_access_sql(asked: &[Value], now_ms: u64) -> String {
    let rows: serde_json::Map<String, Value> = asked
        .iter()
        .map(|one| {
            let mut kept = json!({ "at_ms": now_ms });
            for key in ["principal", "role", "scope"] {
                kept[key] = one[key].clone();
            }
            // Without this the role for a change would count as one that FDAI never gets, and the window could not give it.
            if one["for_change"] == true {
                kept["for_change"] = json!(true);
            }
            (short_hash(&format!("{}|{}|{}", one["principal"], one["role"], one["scope"]).to_ascii_lowercase(), 24), kept)
        })
        .collect();
    let rows = Value::Object(rows).to_string().replace('\'', "''");
    format!(
        "INSERT INTO state_kv (key, value, updated_at) VALUES ('{ASKED_ACCESS_KEY}', '{rows}'::jsonb, NOW()) \
         ON CONFLICT (key) DO UPDATE SET updated_at = NOW(), value = (SELECT COALESCE(jsonb_object_agg(k, v), '{{}}'::jsonb) FROM ( \
             SELECT k, v FROM jsonb_each(state_kv.value || EXCLUDED.value) AS e(k, v) \
             WHERE (v->>'at_ms')::bigint > {} ORDER BY (v->>'at_ms')::bigint DESC LIMIT 50) AS recent) \
         RETURNING 1",
        now_ms.saturating_sub(ASKED_ACCESS_KEPT_MS)
    )
}

/// What questions needed, and what the identities of FDAI lost in Azure, as Core noticed it.
async fn asked_access(db: &crate::db::DbHandle) -> Vec<Value> {
    let sql = format!(
        "SELECT COALESCE(jsonb_agg(one), '[]'::jsonb)::text FROM ( \
             SELECT v AS one FROM state_kv, jsonb_each(value) AS e(k, v) WHERE key = '{ASKED_ACCESS_KEY}' \
             UNION ALL SELECT one FROM state_kv, jsonb_array_elements(value->'lost') AS l(one) WHERE key = '{LOST_ACCESS_KEY}') AS every"
    );
    let found = db.query_single_readonly(&sql).await.ok();
    let value: Value = found.and_then(|f| serde_json::from_str(&crate::db::cell_str(f.rows.first()?, 0)).ok()).unwrap_or_default();
    let since = now_ms().saturating_sub(ASKED_ACCESS_KEPT_MS);
    value.as_array().into_iter().flatten().filter(|one| one["at_ms"].as_u64().is_some_and(|at| at > since)).cloned().collect()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().and_then(|d| u64::try_from(d.as_millis()).ok()).unwrap_or(0)
}

/// The rights that Core was refused while it read for a question, as the chat shows them. They also join the list
/// of missing permissions, so an Owner can give them later. A failure to keep them is no failure of the answer.
pub(crate) async fn access_needs_for_chat(state: &AppState, mut refused: Vec<Value>) -> Vec<Value> {
    if refused.iter().any(|one| one["scope"].as_str().is_some_and(|s| s.starts_with("workspace:"))) {
        // The log service only names the ID that the workspace has there.
        let known = resources(state, Item::Access).await.unwrap_or_default();
        for one in &mut refused {
            let Some(id) = one["scope"].as_str().and_then(|s| s.strip_prefix("workspace:")) else { continue };
            one["scope"] = json!(known.iter().find(|w| w.customer_id.eq_ignore_ascii_case(id)).map(|w| w.id.as_str()));
        }
        refused.retain(|one| one["scope"].is_string());
    }
    let at = now_ms();
    for one in &mut refused {
        one["at_ms"] = json!(at);
    }
    // What only a person may read joins no list, because FDAI never gets that role.
    let for_good: Vec<Value> = refused.iter().filter(|one| one["only_lent"] != true).cloned().collect();
    if !for_good.is_empty() && state.db.settings_mutations_allowed() && state.db.save_counted(&asked_access_sql(&for_good, at)).await.is_err() {
        eprintln!("chat evidence: a missing permission was not added to the list");
    }
    let Ok(found) = compared_access(state, &refused).await else { return Vec::new() };
    let may_lend = !sign_in_app().is_null();
    refused
        .iter()
        .filter_map(|one| {
            let mut need = access::need_for_chat(one, &found.plan, &found.snapshot, &found.design, &found.names)?;
            need["lendable"] = json!(may_lend && need["lendable"] == true && need["is_person"] != true);
            Some(need)
        })
        .collect()
}

/// `refused` is what this question just needed, so the newest time counts.
async fn compared_access(state: &AppState, refused: &[Value]) -> Result<Compared, String> {
    use super::part8_deployment_identities as identities;
    let (snapshot, last, asked) = tokio::join!(identities::fetch_live_rbac_snapshot(state), last_record(state, Item::Access), asked_access(&state.db));
    let mut design = if snapshot.db_measured {
        let manifest = fdai_contracts::azure_identity_manifest::load_embedded_azure_identity_manifest()?;
        identities::build_deployment_identities_payload_filtered(&manifest, &snapshot, "live", None, None, None, None)
    } else {
        Value::Null
    };
    if !design.is_null() {
        design["image_registries"] = json!(crate::repos::code_security_enterprise::running_services::registries_without_permission(&state.db).await);
    }
    let steps = last?["steps"].as_object().cloned().unwrap_or_default();
    let names = crate::repos::overview::fetch_subscription_names(&state.db).await;
    let mut plan = access::plan(&access::pending_setting(), &snapshot, &design, &steps);
    access::add_asked(&mut plan, &snapshot, &design, &steps, &[refused, &asked].concat());
    let use_is_known = subscription_rights::mark_unused(&state.db, &snapshot, &design, &steps, &mut plan).await;
    let subscriptions = subscription_rights::by_subscription(&design, &super::part8c_own_installation::own_installation(&snapshot), &plan, &names);
    Ok(Compared { plan: plan.named(&names), snapshot, design, names, subscriptions, use_is_known })
}

/// The identities of FDAI for the chat, from the same comparison as the screen. `None` when it was not read.
pub(crate) async fn own_identities_for_chat(state: &AppState) -> Option<Value> {
    let Compared { plan, design, names, subscriptions, use_is_known, .. } = compared_access(state, &[]).await.ok()?;
    let accounts: Vec<Value> = design["identities"].as_array().into_iter().flatten().filter_map(|e| access::account_for_chat(e, &names)).collect();
    Some(json!({
        "measured": !design.is_null(), "observed_at": design["evidence_freshness"]["last_synced_at_utc"],
        "missing": plan.grants, "by_hand": plan.by_hand, "removable": plan.revokes, "accounts": accounts,
        "subscriptions": subscriptions, "use_is_known": use_is_known
    }))
}

/// What the screens show about missing permissions. Read only.
async fn access_gaps(State(state): State<AppState>, Query(asked): Query<HashMap<String, String>>, headers: HeaderMap) -> Response {
    let may_change = state.db.settings_mutations_allowed() && recorded_person(&headers, Item::Access).await.is_ok();
    // The notice is for Owners. For everybody else the comparison is not worth its time.
    if !may_change && asked.contains_key("for") {
        return settings_json_response(StatusCode::OK, json!({ "may_change": false }));
    }
    let (compared, requests) = tokio::join!(compared_access(&state, &[]), access_requests::open_by_key(&state));
    let Ok(Compared { plan, subscriptions, use_is_known, .. }) = compared else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "access_not_read");
    };
    settings_json_response(
        StatusCode::OK,
        json!({
            "requests": requests,
            "missing": plan.grants, "by_hand": plan.by_hand, "removable": plan.revokes,
            "subscriptions": subscriptions, "use_is_known": use_is_known,
            "can_sign_in": !sign_in_app().is_null() || uses_cli_sign_in(),
            "may_change": may_change
        }),
    )
}

async fn page() -> Response {
    let html = include_str!("../../../templates/setup/logs.html")
        .replace("/*FDAI_SETUP_STYLE*/", include_str!("../../../templates/setup/logs.css"))
        .replace(
            "/*FDAI_SETUP_SCRIPT*/",
            concat!(
                include_str!("../../../templates/setup/budget.js"),
                include_str!("../../../templates/setup/defender.js"),
                include_str!("../../../templates/setup/policy.js"),
                include_str!("../../../templates/setup/access.js"),
                include_str!("../../../templates/setup/software.js"),
                include_str!("../../../templates/setup/logs.js")
            ),
        );
    // The sign-in answer is in the address of this page, so the page is not stored.
    ([(header::CACHE_CONTROL, "no-store")], Html(html)).into_response()
}

fn refusal(status: StatusCode, code: &str) -> Response {
    settings_json_response(status, json!({ "error": { "code": code } }))
}

/// The sign-in app of a deployed Console.
fn sign_in_app() -> Value {
    let var = |name: &str| std::env::var(name).unwrap_or_default().trim().to_string();
    let tenant = var("FDAI_ENTRA_TENANT_ID");
    let audience = var("FDAI_API_AUDIENCE");
    let client = audience.strip_prefix("api://").unwrap_or(&audience);
    if crate::account_profile::is_uuid(&tenant) && crate::account_profile::is_uuid(client) {
        json!({ "tenant_id": tenant, "client_id": client })
    } else {
        Value::Null
    }
}

/// Whether this Console runs on the person's own computer, where the Azure CLI has their sign-in.
pub(super) fn uses_cli_sign_in() -> bool {
    sign_in_app().is_null()
        && !is_deployed_venue()
        && std::env::var_os("AZURE_FEDERATED_TOKEN_FILE").is_none()
        && std::env::var_os("IDENTITY_ENDPOINT").is_none()
}

fn workspace_ids() -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for name in WORKSPACE_SETTINGS {
        for id in runtime_settings::var(name).unwrap_or_default().split([',', ';', ' ']) {
            let id = id.trim().to_ascii_lowercase();
            if crate::account_profile::is_uuid(&id) && !ids.contains(&id) {
                ids.push(id);
            }
        }
    }
    ids
}

fn safe_segment(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= 128
        && raw != "."
        && raw != ".."
        && raw.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '(' | ')'))
}

/// The real ID from the parts that the inventory keeps. Stored IDs hide the subscription.
fn azure_resource(row: &[Option<String>]) -> Option<AzureResource> {
    let cell = |i: usize| crate::db::cell_str(row, i);
    let (kind, subscription, group, name) = (cell(0), cell(1), cell(2), cell(3));
    if !crate::account_profile::is_uuid(&subscription) || !safe_segment(&group) || !safe_segment(&name) {
        return None;
    }
    Some(AzureResource {
        id: format!("/subscriptions/{subscription}/resourceGroups/{group}/providers/{kind}/{name}"),
        kind,
        name,
        customer_id: cell(4).to_ascii_lowercase(),
        region: cell(5).to_ascii_lowercase().replace(' ', ""),
    })
}

async fn resources(state: &AppState, item: Item) -> Result<Vec<AzureResource>, String> {
    let mut kinds = String::from("operationalinsights/workspaces");
    match item {
        Item::Activity | Item::Entra | Item::Budget | Item::Defender | Item::Policy | Item::Access | Item::Software => {}
        Item::Resources => kinds.push_str("|web/sites|keyvault/vaults|cognitiveservices/accounts"),
        Item::Flow => kinds.push_str("|network/virtualnetworks"),
    }
    let sql = format!(
        "SELECT lower(substring(id from '/providers/([^/]+/[^/]+)/[^/]+$')), \
                p->>'subscriptionId', p->>'resourceGroup', p->>'name', p->'properties'->>'customerId', p->>'location' \
         FROM (SELECT id, properties->'properties' AS p FROM ontology_resource \
               WHERE id ~* '/providers/microsoft\\.({kinds})/[^/]+$') r \
         ORDER BY 1, 4 LIMIT 2000"
    );
    let rows = state.db.query_readonly(&sql).await?.rows;
    Ok(rows.iter().filter_map(|row| azure_resource(row)).collect())
}

fn setting_path(item: Item, resource: Option<&AzureResource>) -> String {
    match (item, resource) {
        (Item::Resources, Some(resource)) => format!("{}{RESOURCE_SUFFIX}", resource.id),
        _ => String::from(ENTRA_PATH),
    }
}

/// The monitored subscriptions, each with the address of its settings.
fn subscription_targets(names: &Value, suffix: &str) -> Vec<Value> {
    let known = names["subscriptions"].as_array().into_iter().flatten();
    known
        .filter_map(|s| Some((s["id"].as_str().filter(|id| crate::account_profile::is_uuid(id))?, s["name"].as_str())))
        .map(|(id, name)| {
            json!({ "path": format!("/subscriptions/{id}{suffix}"), "name": name.unwrap_or(id), "kind": ACTIVITY_GROUPS[0].0 })
        })
        .collect()
}

/// How much a resource did last week, to tell the expected volume before anything is turned on.
/// `daily_bytes` is the volume of a day for each unit of the metric.
fn usage(path: &str, daily_bytes: f64, metric: &str, aggregation: &str) -> Value {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    let end = now - now % 3600;
    let at = crate::repos::evidence::report_schedules::format_utc_rfc3339;
    let metric = metric.replace(' ', "%20");
    let (start, end) = (at(end - i64::from(USAGE_DAYS) * 86_400), at(end));
    json!({
        "path": format!("{path}{METRICS_SUFFIX}"), "daily_bytes": daily_bytes, "aggregation": aggregation.to_ascii_lowercase(),
        "query": format!("api-version={METRICS_API}&metricnames={metric}&aggregation={aggregation}&interval=P1D&timespan={start}/{end}")
    })
}

/// Bytes of one record, measured in workspaces of the development environment.
fn request_usage(resource: &AzureResource) -> Vec<Value> {
    let (metric, aggregation, bytes) = match resource.kind.as_str() {
        "microsoft.web/sites" => ("Requests", "Total", 1000.0),
        "microsoft.keyvault/vaults" => ("ServiceApiHit", "Count", 1500.0),
        "microsoft.cognitiveservices/accounts" => ("TotalCalls", "Total", 900.0),
        _ => return Vec::new(),
    };
    vec![usage(&resource.id, bytes / f64::from(USAGE_DAYS), metric, aggregation)]
}

/// The ID when it is that of a virtual machine or a scale set.
fn machine_id(id: &str) -> Option<&str> {
    let parts: Vec<&str> = id.split('/').collect();
    let is = |i: usize, word: &str| parts[i].eq_ignore_ascii_case(word);
    (parts.len() == 9
        && parts[0].is_empty()
        && is(1, "subscriptions")
        && crate::account_profile::is_uuid(parts[2])
        && is(3, "resourceGroups")
        && safe_segment(parts[4])
        && is(5, "providers")
        && is(6, "Microsoft.Compute")
        && (is(7, "virtualMachines") || is(7, "virtualMachineScaleSets"))
        && safe_segment(parts[8]))
    .then_some(id)
}

/// The machines of each network, with the number of machines behind each ID.
async fn machines(state: &AppState) -> Result<HashMap<String, Vec<(String, f64)>>, String> {
    let rows = state
        .db
        .query_readonly(
            "SELECT DISTINCT lower(split_part(s.v #>> '{}', '/subnets/', 1)), \
                    COALESCE(p #>> '{properties,virtualMachine,id}', \
                             '/subscriptions/' || (p->>'subscriptionId') || '/resourceGroups/' || (p->>'resourceGroup') \
                             || '/providers/Microsoft.Compute/virtualMachineScaleSets/' || (p->>'name')), \
                    COALESCE(p #>> '{sku,capacity}', '1') \
             FROM (SELECT properties->'properties' AS p FROM ontology_resource \
                   WHERE id ~* '/providers/microsoft\\.(network/networkinterfaces|compute/virtualmachinescalesets)/[^/]+$') r, \
                  jsonb_path_query(p, '$.**.subnet.id') s(v) \
             WHERE p #> '{properties,virtualMachine}' IS NOT NULL OR p #> '{properties,virtualMachineProfile}' IS NOT NULL \
             ORDER BY 1, 2 LIMIT 5000",
        )
        .await?
        .rows;
    let mut out: HashMap<String, Vec<(String, f64)>> = HashMap::new();
    for row in &rows {
        let cell = |i: usize| crate::db::cell_str(row, i);
        if let Some(id) = machine_id(&cell(1)) {
            out.entry(cell(0)).or_default().push((id.to_string(), cell(2).parse().unwrap_or(1.0)));
        }
    }
    Ok(out)
}

fn flow_usage(machines: &[(String, f64)]) -> Vec<Value> {
    let daily = f64::from(FLOW_RECORD_BYTES * 24 * 60 / USAGE_DAYS);
    machines.iter().take(MAX_MACHINES).map(|(id, count)| usage(id, daily * count, "Outbound Flows", "Average")).collect()
}

fn short_hash(text: &str, digits: usize) -> String {
    let hash = fdai_contracts::digest::sha256_hex_raw(text.to_ascii_lowercase().as_bytes());
    hash.chars().take(digits).collect()
}

/// The storage account that FDAI makes for the flow records of one region, next to the workspace.
fn storage_path(workspace: &AzureResource, region: &str) -> Option<String> {
    let group = workspace.id.split("/providers/").next()?;
    let hash = short_hash(&format!("{}|{region}", workspace.id), 16);
    Some(format!("{group}/providers/Microsoft.Storage/storageAccounts/fdaiflow{hash}"))
}

/// Networks can share a name, so the name of a flow log also holds a part made from the whole ID.
fn flow_log_name(network: &AzureResource) -> String {
    let name: String = network.name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    format!("{}-{name}-{}", Item::Flow.setting_name(), short_hash(&network.id, 8))
}

struct Plan {
    workspaces: Vec<Value>,
    targets: Vec<Value>,
    total: usize,
}

async fn plan_of(state: &AppState, item: Item) -> Result<Plan, String> {
    let wanted = workspace_ids();
    let found = resources(state, item).await?;
    let mut workspaces: Vec<Value> = Vec::new();
    for id in &wanted {
        if let Some(workspace) = found.iter().find(|r| r.customer_id == *id) {
            let storage: serde_json::Map<String, Value> = found
                .iter()
                .filter(|r| item == Item::Flow && r.kind == NETWORK_KIND)
                .filter_map(|r| Some((r.region.clone(), json!(storage_path(workspace, &r.region)?))))
                .collect();
            workspaces.push(json!({ "id": workspace.id, "name": workspace.name, "customer_id": id, "region": workspace.region, "storage": storage }));
        }
    }
    let machines = if item == Item::Flow { machines(state).await? } else { HashMap::new() };
    let targets: Vec<Value> = match item {
        Item::Activity | Item::Budget | Item::Defender | Item::Policy => {
            let names = crate::repos::overview::fetch_subscription_names(&state.db).await;
            if names["measurement_status"] != "measured" {
                return Err(String::from("the monitored subscriptions were not read"));
            }
            match item {
                Item::Budget => budget::with_cost_paths(subscription_targets(&names, budget::SUFFIX)),
                Item::Policy => subscription_targets(&names, policy::SUFFIX),
                Item::Defender => {
                    let (report, records) = tokio::try_join!(defender_report(state), defender_records(state))?;
                    defender::with_costs(subscription_targets(&names, defender::SUFFIX), report.as_ref(), &records)
                }
                _ => subscription_targets(&names, RESOURCE_SUFFIX),
            }
        }
        Item::Access => access_plan(state).await?.targets(),
        Item::Software => software::targets(state).await?,
        Item::Entra => vec![json!({ "path": setting_path(item, None), "name": "Microsoft Entra ID", "kind": "entra" })],
        Item::Resources => found
            .iter()
            .filter(|r| RESOURCE_GROUPS.iter().any(|(kind, ..)| r.kind == *kind))
            .map(|r| json!({ "path": setting_path(item, Some(r)), "name": r.name, "kind": r.kind, "usage": request_usage(r) }))
            .collect(),
        Item::Flow => found
            .iter()
            .filter(|r| r.kind == NETWORK_KIND && !r.region.is_empty())
            .map(|r| {
                let machines = machines.get(&r.id.to_ascii_lowercase()).map(Vec::as_slice).unwrap_or_default();
                json!({ "path": r.id, "name": r.name, "kind": r.kind, "region": r.region, "log_name": flow_log_name(r),
                    "machines": machines.len(), "usage": flow_usage(machines) })
            })
            .collect(),
    };
    let total = targets.len();
    // Permissions and machines have an own limit, because the page picks from them by key.
    let most = if matches!(item, Item::Access | Item::Software) { usize::MAX } else { MAX_TARGETS };
    Ok(Plan { workspaces, targets: targets.into_iter().take(most).collect(), total })
}

async fn recorded_person(headers: &HeaderMap, item: Item) -> Result<MutationActor, (StatusCode, &'static str)> {
    // Azure decides who may change its log settings. Here the person only has to be known.
    verify_mutation_actor(headers, true, item.who_may_change()).await
}

async fn plan(State(state): State<AppState>, UrlPath(item): UrlPath<String>, headers: HeaderMap) -> Response {
    let Some(item) = Item::parse(&item) else {
        return refusal(StatusCode::NOT_FOUND, "unknown_log_setup");
    };
    let (plan, last) = tokio::join!(plan_of(&state, item), last_record(&state, item));
    let (Ok(plan), Ok(last)) = (plan, last) else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "log_setup_not_read");
    };
    let groups: Vec<Value> = item
        .groups()
        .iter()
        .map(|(name, categories, licence)| json!({ "name": name, "categories": categories, "licence": licence }))
        .collect();
    settings_json_response(
        StatusCode::OK,
        json!({
            "item": item.as_str(),
            "setting_name": item.setting_name(),
            "api_version": item.api_version(),
            "storage_api_version": STORAGE_API,
            "groups": groups,
            "cost_question": if item == Item::Budget { budget::cost_question() } else { Value::Null },
            "bodies": match item { Item::Defender => defender::bodies(), Item::Software => software::bodies(), _ => Value::Null },
            "checks": if item == Item::Policy { policy::checks() } else { Value::Null },
            "list_query": if item == Item::Policy { format!("api-version={}&{}", policy::API, policy::LIST_QUERY) } else { String::new() },
            "workspace_configured": !workspace_ids().is_empty(),
            "workspaces": plan.workspaces,
            "targets": plan.targets,
            "target_total": plan.total,
            "sign_in": sign_in_app(),
            "cli_sign_in": uses_cli_sign_in(),
            "may_change": state.db.settings_mutations_allowed() && recorded_person(&headers, item).await.is_ok(),
            "last": last
        }),
    )
}

/// The person who asks, when the request comes from this Console and may be recorded.
async fn person_for_change(state: &AppState, headers: &HeaderMap, item: Item) -> Result<MutationActor, Response> {
    if validate_same_origin_mutation(headers).is_err() {
        return Err(refusal(StatusCode::FORBIDDEN, "cross_origin_forbidden"));
    }
    if !state.db.settings_mutations_allowed() {
        return Err(refusal(StatusCode::SERVICE_UNAVAILABLE, "writes_disabled"));
    }
    recorded_person(headers, item).await.map_err(|(status, code)| refusal(status, code))
}

#[derive(Deserialize)]
struct RecordRequest {
    /// `started` is saved before the change, the others after it.
    phase: String,
    workspace: String,
    #[serde(default)]
    account: String,
    #[serde(default)]
    changed: usize,
    #[serde(default)]
    failed: usize,
    /// What changed in each subscription, for a budget, a plan and a policy.
    #[serde(default)]
    details: Vec<Detail>,
}

/// One subscription in the record of a change. E-mail addresses stay in Azure.
#[derive(Deserialize, serde::Serialize)]
struct Detail {
    name: String,
    #[serde(default)]
    amount_before: Option<f64>,
    #[serde(default)]
    amount: Option<f64>,
    #[serde(default)]
    unit: String,
    /// ID of the subscription, for a Defender plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scope: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plan: Option<String>,
    /// The policies that were assigned or removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    checks: Vec<String>,
    /// Key of the permission in the plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    access: Option<String>,
    /// For how long the permission was given. Without it, it stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hours: Option<u64>,
    /// Azure does not end this permission by itself, so FDAI reminds the Owners.
    #[serde(default)]
    reminds: bool,
}

impl Detail {
    fn is_valid(&self) -> bool {
        self.name.len() <= 200
            && self.unit.len() <= 8
            && self.scope.as_deref().is_none_or(crate::account_profile::is_uuid)
            && self.plan.as_deref().is_none_or(defender::is_plan)
            && self.checks.len() <= 20
            && self.checks.iter().all(|c| policy::is_check(c))
            && self.access.as_deref().map(|k| k.strip_suffix(disk_copy::MARK).unwrap_or(k)).is_none_or(|k| k.len() == 16 && k.bytes().all(|b| b.is_ascii_hexdigit()))
    }
}

/// The key of the row that holds the last step. Each Defender plan of each subscription has its own,
/// because only a plan that FDAI turned on may be turned off again.
fn row_key(item: Item, details: &[Detail]) -> Option<String> {
    if item != Item::Defender {
        return Some(item.record_key());
    }
    match details {
        [Detail { scope: Some(scope), plan: Some(plan), .. }] => Some(format!("{}{}:{plan}", defender::RECORD_PREFIX, scope.to_ascii_lowercase())),
        _ => None,
    }
}

const PHASES: [&str; 5] = ["started", "applied", "failed", "undo_started", "undone"];

async fn record(
    State(state): State<AppState>,
    UrlPath(item): UrlPath<String>,
    headers: HeaderMap,
    Json(request): Json<RecordRequest>,
) -> Response {
    let Some(item) = Item::parse(&item) else {
        return refusal(StatusCode::NOT_FOUND, "unknown_log_setup");
    };
    let person = match person_for_change(&state, &headers, item).await {
        Ok(person) => person,
        Err(response) => return response,
    };
    if !PHASES.contains(&request.phase.as_str())
        || request.workspace.len() > 400
        || request.account.len() > 200
        || request.details.len() > MAX_TARGETS * 3
        || !request.details.iter().all(Detail::is_valid)
    {
        return refusal(StatusCode::BAD_REQUEST, "log_setup_record_invalid");
    }
    let Some(key) = row_key(item, &request.details) else {
        return refusal(StatusCode::BAD_REQUEST, "log_setup_record_invalid");
    };
    let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let mut value = json!({
        "phase": request.phase, "workspace": request.workspace, "setting_name": item.setting_name(),
        "azure_account": request.account, "changed": request.changed, "failed": request.failed, "details": request.details,
        "at_ms": now_ms as u64, "actor_id": person.id, "actor_name": person.name
    });
    if let ([Detail { scope: Some(scope), plan: Some(plan), .. }], Item::Defender) = (request.details.as_slice(), item) {
        let Ok(records) = defender_records(&state).await else {
            return refusal(StatusCode::SERVICE_UNAVAILABLE, "log_setup_not_recorded");
        };
        let before = records.iter().find(|r| r["plan"] == plan.as_str() && r["scope"] == scope.to_ascii_lowercase());
        value["scope"] = json!(scope.to_ascii_lowercase());
        value["plan"] = json!(plan);
        value["made"] = json!(defender::made_after(&request.phase, before));
        // Azure tells since when a plan is on. A plan that somebody turned on again later is not ours.
        value["turned_on_ms"] = if request.phase == "started" { value["at_ms"].clone() } else { before.map_or(Value::Null, |b| b["turned_on_ms"].clone()) };
    }
    let mut kept = Value::Null;
    if item == Item::Access {
        let (Ok(plan), Ok(before)) = tokio::join!(plan_of(&state, item), last_record(&state, item)) else {
            return refusal(StatusCode::SERVICE_UNAVAILABLE, "log_setup_not_recorded");
        };
        let keys: Vec<&str> = request.details.iter().filter_map(|d| d.access.as_deref()).collect();
        // The record says what the plan holds, not what the page claims.
        let times: Vec<(Option<u64>, bool)> = request.details.iter().map(|d| (d.hours, d.reminds)).collect();
        let rows = access::described(&plan.targets, &before, &keys).and_then(|rows| access::with_times(rows, &times, now_ms as u64));
        let Some(rows) = rows else {
            return refusal(StatusCode::BAD_REQUEST, "log_setup_record_invalid");
        };
        let change = if request.phase.starts_with("und") { "revoke" } else { "grant" };
        if keys.len() != request.details.len() || (request.phase != "failed" && rows.iter().any(|r| r["change"] != change)) {
            return refusal(StatusCode::BAD_REQUEST, "log_setup_record_invalid");
        }
        kept = json!({
            "asked": if request.phase.ends_with("started") { json!(rows) } else { before["asked"].clone() },
            "steps": access::steps_after(&before, &request.phase, &rows, now_ms as u64)
        });
        value["details"] = json!(rows);
    }
    if item == Item::Software {
        let (Ok(plan), Ok(before)) = tokio::join!(plan_of(&state, item), last_record(&state, item)) else {
            return refusal(StatusCode::SERVICE_UNAVAILABLE, "log_setup_not_recorded");
        };
        let keys: Vec<&str> = request.details.iter().filter_map(|d| d.access.as_deref()).collect();
        let rows = software::described(&plan.targets, &keys)
            // Only what was made for a copy can be taken back, and one copy is approved at a time.
            .filter(|_| keys.len() == request.details.len() && (keys.len() == 1 || !keys.iter().any(|k| k.ends_with(disk_copy::MARK))))
            .filter(|_| !request.phase.starts_with("und") || keys.iter().all(|k| k.ends_with(disk_copy::MARK)));
        let Some(rows) = rows else {
            return refusal(StatusCode::BAD_REQUEST, "log_setup_record_invalid");
        };
        kept = json!({
            "approved": software::approved_after(&before, &request.phase, &keys, now_ms as u64),
            "copies": software::copies_after(&before, &request.phase, &rows, now_ms as u64)
        });
        value["details"] = json!(rows);
    }
    let kind = format!("settings.logs.{}.{}", item.as_str(), request.phase);
    // Core copies this row to the audit log. Before a change it has to be there.
    let change = azure_setting_change_sql(item.as_str(), &value);
    for (name, part) in kept.as_object().into_iter().flatten() {
        value[name] = part.clone();
    }
    if state.db.save_counted(&change).await != Ok(1) {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "log_setup_not_recorded");
    }
    // fdai-ignore: fdai-ql/rust-csrf-missing-or-weak reason=requests of another origin were refused above, and the person must send a verified token
    match state
        .db
        .execute_audited_kv_mutation(&key, &value.to_string(), &person.id, &kind, &now_ms.to_string())
        .await
    {
        Ok(_) => {
            if item == Item::Access && request.phase == "applied" {
                let keys: Vec<&str> = request.details.iter().filter_map(|d| d.access.as_deref()).collect();
                access_requests::settle(&state, &keys, "given", &person).await;
            }
            settings_json_response(StatusCode::OK, json!({ "persisted": true }))
        }
        Err(_) => refusal(StatusCode::SERVICE_UNAVAILABLE, "log_setup_not_recorded"),
    }
}

#[derive(Deserialize)]
struct AzureRequest {
    method: String,
    path: String,
    #[serde(default)]
    body: Value,
    #[serde(default)]
    query: String,
}

/// The Azure address of a request that belongs to this plan, and `None` for every other request.
fn allowed_url(item: Item, plan: &Plan, request: &AzureRequest) -> Option<String> {
    let usage = plan.targets.iter().filter_map(|t| t["usage"].as_array()).flatten().find(|u| u["path"] == request.path.as_str());
    if let Some(query) = usage.and_then(|u| u["query"].as_str()) {
        return (request.method == "GET").then(|| format!("{ARM}{}?{query}", request.path));
    }
    if item == Item::Flow {
        return allowed_flow_url(plan, request);
    }
    if item == Item::Budget {
        return budget::allowed(&plan.targets, &request.method, &request.path, &request.body)
            .then(|| format!("{ARM}{}?api-version={}", request.path, budget::API));
    }
    if item == Item::Defender {
        return defender::allowed(&plan.targets, &request.method, &request.path, &request.body)
            .then(|| format!("{ARM}{}?api-version={}", request.path, defender::API));
    }
    if item == Item::Policy {
        let list = request.path.ends_with(policy::SUFFIX).then(|| format!("&{}", policy::LIST_QUERY)).unwrap_or_default();
        return policy::allowed(&plan.targets, &request.method, &request.path, &request.body)
            .then(|| format!("{ARM}{}?api-version={}{list}", request.path, policy::API));
    }
    if item == Item::Software {
        return software::allowed(&plan.targets, &request.method, &request.path, &request.query, &request.body).map(|address| format!("{ARM}{address}"));
    }
    if item == Item::Access {
        return access::allowed(&plan.targets, &request.method, &request.path, &request.query, &request.body)
            .map(|query| format!("{ARM}{}?{query}", request.path));
    }
    let base = plan
        .targets
        .iter()
        .filter_map(|t| t["path"].as_str())
        .find(|path| request.path.strip_prefix(path).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || rest == "Categories"))?;
    let rest = &request.path[base.len()..];
    let ours = rest.strip_prefix('/').is_some_and(|name| safe_segment(name) && name.starts_with(item.setting_name()));
    let known_workspace = || {
        let target = request.body.pointer("/properties/workspaceId").and_then(Value::as_str);
        target.is_some_and(|id| plan.workspaces.iter().any(|w| w["id"].as_str().is_some_and(|known| known.eq_ignore_ascii_case(id))))
    };
    let allowed = match request.method.as_str() {
        "GET" => rest.is_empty() || rest == "Categories" || ours,
        "PUT" => ours && known_workspace(),
        "DELETE" => ours,
        _ => false,
    };
    allowed.then(|| format!("{ARM}{}?api-version={}", request.path, item.api_version()))
}

/// The same for flow logs: the Network Watchers of the planned networks, the flow logs that FDAI
/// names, and the storage accounts that FDAI names.
fn allowed_flow_url(plan: &Plan, request: &AzureRequest) -> Option<String> {
    let method = request.method.as_str();
    let same = |a: &Value, b: Option<&str>| a.as_str().zip(b).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b));
    let asked = |pointer: &str| request.body.pointer(pointer).and_then(Value::as_str);
    let storage = |path: Option<&str>, region: Option<&str>| {
        plan.workspaces.iter().filter_map(|w| w["storage"].as_object()).flatten().any(|(place, known)| {
            same(known, path) && region.is_none_or(|region| region == place)
        })
    };
    if storage(Some(&request.path), None) {
        let allowed = match method {
            "GET" | "DELETE" => true,
            "PUT" => storage(Some(&request.path), asked("/location")),
            _ => false,
        };
        return allowed.then(|| format!("{ARM}{}?api-version={STORAGE_API}", request.path));
    }
    let parts: Vec<&str> = request.path.split('/').collect();
    let in_plan = |subscription: &str| {
        plan.targets.iter().filter_map(|t| t["path"].as_str()?.split('/').nth(2)).any(|s| s.eq_ignore_ascii_case(subscription))
    };
    let is = |i: usize, word: &str| parts[i].eq_ignore_ascii_case(word);
    let allowed = match parts.len() {
        // /subscriptions/{id}/providers/Microsoft.Network/networkWatchers
        6 => method == "GET" && is(3, "providers") && is(4, "Microsoft.Network") && is(5, "networkWatchers"),
        // /subscriptions/{id}/resourceGroups/{group}/providers/Microsoft.Network/networkWatchers/{name}/flowLogs[/{log}]
        10 | 11 => {
            let planned = |t: &&Value| parts.len() == 11 && same(&t["log_name"], Some(parts[10]));
            is(3, "resourceGroups")
                && safe_segment(parts[4])
                && is(5, "providers")
                && is(6, "Microsoft.Network")
                && is(7, "networkWatchers")
                && safe_segment(parts[8])
                && is(9, "flowLogs")
                && match (method, plan.targets.iter().find(planned)) {
                    ("GET", None) => parts.len() == 10,
                    ("GET" | "DELETE", Some(_)) => true,
                    ("PUT", Some(network)) => {
                        let workspace = asked("/properties/flowAnalyticsConfiguration/networkWatcherFlowAnalyticsConfiguration/workspaceResourceId");
                        same(&network["path"], asked("/properties/targetResourceId"))
                            && storage(asked("/properties/storageId"), network["region"].as_str())
                            && plan.workspaces.iter().any(|w| same(&w["id"], workspace))
                    }
                    _ => false,
                }
        }
        _ => false,
    };
    (allowed && parts[0].is_empty() && is(1, "subscriptions") && in_plan(parts[2]))
        .then(|| format!("{ARM}{}?api-version={NETWORK_API}", request.path))
}

async fn azure(
    State(state): State<AppState>,
    UrlPath(item): UrlPath<String>,
    headers: HeaderMap,
    Json(request): Json<AzureRequest>,
) -> Response {
    if !uses_cli_sign_in() {
        return refusal(StatusCode::NOT_FOUND, "cli_sign_in_not_used");
    }
    let Some(item) = Item::parse(&item) else {
        return refusal(StatusCode::NOT_FOUND, "unknown_log_setup");
    };
    if let Err(response) = person_for_change(&state, &headers, item).await {
        return response;
    }
    let Ok(plan) = plan_of(&state, item).await else {
        return refusal(StatusCode::SERVICE_UNAVAILABLE, "log_setup_not_read");
    };
    let Some(url) = allowed_url(item, &plan, &request) else {
        return refusal(StatusCode::BAD_REQUEST, "azure_request_not_in_plan");
    };
    match send_with_cli_sign_in(&url, &request).await {
        // The page needs the answer of Azure as it is, with its status.
        Ok((status, body, progress)) => settings_json_response(StatusCode::OK, json!({ "status": status, "body": body, "progress": progress })),
        Err(code) => refusal(StatusCode::BAD_GATEWAY, code),
    }
}

async fn send_with_cli_sign_in(url: &str, request: &AzureRequest) -> Result<(u16, Value, Option<String>), &'static str> {
    let adapter = fdai_adapter_cloud::KeylessAzureAdapter::try_new(None).map_err(|_| "azure_cli_not_signed_in")?;
    let (token, _) = adapter
        .acquire_bearer_token_for_mode(ARM, AzureAuthMode::SignedInUser, None, None)
        .await
        .map_err(|_| "azure_cli_not_signed_in")?;
    let method = Method::from_bytes(request.method.as_bytes()).map_err(|_| "azure_request_not_in_plan")?;
    let body = if request.body.is_null() { Bytes::new() } else { Bytes::from(request.body.to_string()) };
    let call = Request::builder()
        .method(method)
        .uri(url)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Full::new(body))
        .map_err(|_| "azure_request_not_in_plan")?;
    let client: Client<ServiceHttpConnector, Full<Bytes>> =
        build_service_http_client(Duration::from_secs(10), 1, Duration::from_secs(5));
    let answer = async {
        let response = client.request(call).await.map_err(|_| "azure_not_reached")?;
        let status = response.status().as_u16();
        // Where Azure tells how far a long request is. It has to belong to the plan as well.
        let progress = ["azure-asyncoperation", "location"].iter().find_map(|name| response.headers().get(*name)?.to_str().ok()).map(str::to_owned);
        let bytes = http_body_util::Limited::new(response.into_body(), MAX_ANSWER_BYTES)
            .collect()
            .await
            .map_err(|_| "azure_not_reached")?
            .to_bytes();
        Ok((status, serde_json::from_slice(&bytes).unwrap_or(Value::Null), progress))
    };
    timeout(Duration::from_secs(40), answer).await.map_err(|_| "azure_not_reached")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::test_graph::TestGraph;

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_right_that_was_asked_for_is_kept_once_and_for_a_week() {
        let graph = TestGraph::create("asked_access", &[], &[]).await;
        graph.run("CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb NOT NULL, updated_at timestamptz NOT NULL DEFAULT now())").await;
        let writer = graph.writable();
        let day = 86_400_000_u64;
        let ask = |scope: &str| json!({ "principal": "p", "role": "Reader", "scope": scope, "action": "o'x" });
        let change = json!({ "principal": "p", "role": "Virtual Machine Contributor", "scope": "/vm", "for_change": true });
        assert!(asked_access_sql(&[change], 1).contains(r#""for_change":true"#) && !asked_access_sql(&[ask("/a")], 1).contains("for_change"));
        let kept = async || {
            let found = graph.db.query_single_readonly(&format!("SELECT value::text FROM state_kv WHERE key = '{ASKED_ACCESS_KEY}'")).await.unwrap();
            let value: Value = serde_json::from_str(&crate::db::cell_str(&found.rows[0], 0)).unwrap();
            let mut scopes: Vec<(String, u64)> = value.as_object().unwrap().values().map(|v| (v["scope"].as_str().unwrap().into(), v["at_ms"].as_u64().unwrap() / day)).collect();
            scopes.sort();
            scopes
        };
        assert_eq!(writer.save_counted(&asked_access_sql(&[ask("/a"), ask("/b")], 10 * day)).await, Ok(1));
        assert_eq!(writer.save_counted(&asked_access_sql(&[ask("/A"), ask("/c")], 12 * day)).await, Ok(1));
        assert_eq!(kept().await, [("/A".into(), 12), ("/b".into(), 10), ("/c".into(), 12)]);
        assert_eq!(writer.save_counted(&asked_access_sql(&[ask("/d")], 18 * day)).await, Ok(1));
        assert_eq!(kept().await, [("/A".into(), 12), ("/c".into(), 12), ("/d".into(), 18)]);

        // Core tells what the identities of FDAI lost. Both are offered for a week.
        let now = now_ms();
        graph.run("DELETE FROM state_kv").await;
        let lost = |scope: &str, at_ms: u64| json!({ "principal": "p", "role": "Reader", "scope": scope, "at_ms": at_ms, "told": "t" });
        let record = json!({ "rights": {}, "lost": [lost("/new", now), lost("/old", now - 8 * day)] });
        graph.run(&format!("INSERT INTO state_kv (key, value) VALUES ('{LOST_ACCESS_KEY}', '{record}'::jsonb)")).await;
        let offered = async || asked_access(&graph.db).await.into_iter().map(|one| one["scope"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(offered().await, ["/new"]);
        assert_eq!(writer.save_counted(&asked_access_sql(&[ask("/e")], now)).await, Ok(1));
        assert_eq!(offered().await.len(), 2);
        graph.remove().await;
    }


    const WORKSPACE: &str = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/microsoft.operationalinsights/workspaces/log";

    fn plan() -> Plan {
        Plan {
            workspaces: vec![json!({ "id": WORKSPACE })],
            targets: vec![json!({ "path": ENTRA_PATH })],
            total: 1,
        }
    }

    fn allowed(method: &str, path: &str, workspace: &str) -> bool {
        let request = AzureRequest {
            method: method.into(),
            path: path.into(),
            body: json!({ "properties": { "workspaceId": workspace } }),
            query: String::new(),
        };
        allowed_url(Item::Entra, &plan(), &request).is_some()
    }

    #[test]
    fn only_the_settings_of_the_plan_can_be_changed() {
        let ours = format!("{ENTRA_PATH}/fdai-entra-logs");
        assert!(allowed("GET", ENTRA_PATH, ""));
        assert!(allowed("PUT", &ours, WORKSPACE));
        assert!(allowed("DELETE", &ours, ""));
        for (method, path, workspace) in [
            ("PUT", ours.as_str(), "/subscriptions/other"),
            ("DELETE", ENTRA_PATH, ""),
            ("DELETE", &format!("{ENTRA_PATH}/someone-else"), ""),
            ("DELETE", &format!("{ENTRA_PATH}/fdai-entra-logs/../x"), ""),
            ("GET", &format!("{ENTRA_PATH}/fdai-entra-logs?x=1"), ""),
            ("GET", "/subscriptions/00000000-0000-0000-0000-000000000001", ""),
            ("POST", &ours, WORKSPACE),
        ] {
            assert!(!allowed(method, path, workspace), "{method} {path}");
        }
    }

    #[test]
    fn the_activity_log_is_set_only_for_monitored_subscriptions() {
        let id = "00000000-0000-0000-0000-000000000001";
        let names = json!({ "subscriptions": [{ "id": id, "name": "Example" }, { "id": null, "name": "Unknown" }, { "id": "x/../y", "name": null }] });
        let targets = subscription_targets(&names, RESOURCE_SUFFIX);
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0]["name"], "Example");
        let plan = Plan { workspaces: vec![json!({ "id": WORKSPACE })], targets, total: 1 };
        let base = format!("/subscriptions/{id}{RESOURCE_SUFFIX}");
        let allowed = |method: &str, path: &str| {
            let body = json!({ "properties": { "workspaceId": WORKSPACE } });
            allowed_url(Item::Activity, &plan, &AzureRequest { method: method.into(), path: path.into(), body, query: String::new() }).is_some()
        };
        assert!(allowed("GET", &base) && allowed("PUT", &format!("{base}/fdai-activity-log")));
        assert!(!allowed("DELETE", &format!("{base}/theirs")));
        assert!(!allowed("GET", &base.replace("0001/", "0002/")));
    }

    #[test]
    fn the_usage_of_planned_resources_can_be_read_and_no_other() {
        let machine = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm";
        assert_eq!(machine_id(machine), Some(machine));
        assert_eq!(machine_id(&machine.replace("Compute", "Storage")), None);
        assert_eq!(machine_id(&format!("{machine}/x")), None);
        let usage = flow_usage(&[(String::from(machine), 2.0)]);
        // 7 days with 10 connections on each of two machines: 10 * 2 * 1440 records of 130 bytes a day.
        let daily = usage[0]["daily_bytes"].as_f64().unwrap() * 7.0 * 10.0;
        assert!((daily / (10.0 * 2.0 * 1440.0 * 130.0) - 1.0).abs() < 0.001, "{daily}");
        let plan = Plan { workspaces: Vec::new(), targets: vec![json!({ "path": "/net", "usage": usage })], total: 1 };
        let url = |method: &str, path: &str| allowed_url(Item::Flow, &plan, &AzureRequest { method: method.into(), path: path.into(), body: Value::Null, query: String::new() });
        let path = format!("{machine}{METRICS_SUFFIX}");
        let asked = url("GET", &path).unwrap();
        assert!(asked.starts_with(&format!("{ARM}{path}?api-version=")) && asked.contains("Outbound%20Flows"), "{asked}");
        assert_eq!(url("PUT", &path), None);
        assert_eq!(url("GET", &path.replace("/vm/", "/other/")), None);
    }

    #[test]
    fn a_resource_without_a_readable_subscription_is_left_out() {
        let row = |subscription: &str| {
            ["microsoft.keyvault/vaults", subscription, "rg", "kv", "", "Korea Central"].map(|c| Some(String::from(c))).to_vec()
        };
        let found = azure_resource(&row("00000000-0000-0000-0000-000000000001")).map(|r| r.id);
        let expected = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/microsoft.keyvault/vaults/kv";
        assert_eq!(found.as_deref(), Some(expected));
        assert_eq!(azure_resource(&row("scope-0123")), None);
    }

    #[test]
    fn flow_logs_are_changed_only_for_planned_networks_with_the_own_storage() {
        let resource = |id: &str, kind: &str, region: &str| AzureResource {
            id: id.into(),
            kind: kind.into(),
            name: id.rsplit('/').next().unwrap_or_default().into(),
            customer_id: String::new(),
            region: region.into(),
        };
        let sub = "/subscriptions/00000000-0000-0000-0000-000000000001";
        let network = resource(&format!("{sub}/resourceGroups/rg/providers/{NETWORK_KIND}/vnet"), NETWORK_KIND, "koreacentral");
        let storage = storage_path(&resource(WORKSPACE, "", ""), "koreacentral").unwrap();
        let (group, account) = storage.rsplit_once('/').unwrap();
        assert!(group.starts_with(&format!("{sub}/resourceGroups/rg/")));
        assert!(account.len() == 24 && account.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()));
        let log = flow_log_name(&network);
        let plan = Plan {
            workspaces: vec![json!({ "id": WORKSPACE, "storage": { "koreacentral": storage } })],
            targets: vec![json!({ "path": network.id, "log_name": log, "region": network.region })],
            total: 1,
        };
        let watcher = format!("{sub}/resourceGroups/NetworkWatcherRG/providers/Microsoft.Network/networkWatchers/w");
        let allowed = |method: &str, path: &str, body: Value| {
            allowed_url(Item::Flow, &plan, &AzureRequest { method: method.into(), path: path.into(), body, query: String::new() }).is_some()
        };
        let body = |target: &str, storage: &str, workspace: &str| {
            json!({ "properties": { "targetResourceId": target, "storageId": storage,
                "flowAnalyticsConfiguration": { "networkWatcherFlowAnalyticsConfiguration": { "workspaceResourceId": workspace } } } })
        };
        let ours = format!("{watcher}/flowLogs/{log}");
        for (method, path, body) in [
            ("GET", format!("{sub}/providers/Microsoft.Network/networkWatchers"), Value::Null),
            ("GET", format!("{watcher}/flowLogs"), Value::Null),
            ("PUT", ours.clone(), body(&network.id, &storage, WORKSPACE)),
            ("DELETE", ours.clone(), Value::Null),
            ("PUT", storage.clone(), json!({ "location": "koreacentral" })),
            ("DELETE", storage.clone(), Value::Null),
        ] {
            assert!(allowed(method, &path, body), "{method} {path}");
        }
        for (method, path, body) in [
            ("PUT", ours.clone(), body("/subscriptions/other", &storage, WORKSPACE)),
            ("PUT", ours.clone(), body(&network.id, "/subscriptions/other", WORKSPACE)),
            ("PUT", ours.clone(), body(&network.id, &storage, "/subscriptions/other")),
            ("PUT", storage.clone(), json!({ "location": "eastus" })),
            ("DELETE", watcher.clone(), Value::Null),
            ("DELETE", format!("{watcher}/flowLogs"), Value::Null),
            ("DELETE", format!("{watcher}/flowLogs/someone-else"), Value::Null),
            ("GET", format!("{watcher}/flowLogs/{log}?x=1"), Value::Null),
            ("DELETE", format!("{group}/other"), Value::Null),
            ("GET", String::from("/subscriptions/00000000-0000-0000-0000-000000000002/providers/Microsoft.Network/networkWatchers"), Value::Null),
        ] {
            assert!(!allowed(method, &path, body), "{method} {path}");
        }
    }
}
