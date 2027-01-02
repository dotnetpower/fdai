// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Deployment Identity Manifest & Live Azure RBAC Reconciliation API.
//! Exposes `/api/v1/settings/iam/identities` and `/api/v1/settings/iam/identities/export`.
//! Strictly read-only: never mutates Azure RBAC or infrastructure directly.

#[allow(unused_imports)]
use super::*;
use super::part8b_vault_secrets as vault;
use super::part9_deployment_identity_audit as audit;
use fdai_contracts::azure_identity_manifest::{
    azure_identity_manifest_digest_hex, load_embedded_azure_identity_manifest,
    validate_azure_identity_manifest, AzureIdentityEntry, AzureIdentityManifest,
    EMBEDDED_AZURE_IDENTITY_MANIFEST_JSON,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Default, Deserialize)]
pub(super) struct DeploymentIdentitiesQuery {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub subscription_id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct DeploymentIdentitiesExportQuery {
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub subscription_id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ObservedManagedIdentity {
    pub resource_id: String,
    pub name: String,
    pub subscription_id: String,
    pub resource_group: String,
    pub principal_id: String,
    pub client_id: String,
    pub component_tag: String,
    pub vertical_tag: String,
    /// Group that the installer made for the reader identities of this resource group, when there is one.
    pub reader_group: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ObservedRoleAssignment {
    pub principal_id: String,
    pub principal_type: String,
    pub role_definition_id: String,
    pub role_name: String,
    pub scope: String,
    /// Name of the assignment in Azure.
    pub name: String,
    /// When Azure says that it was given. Empty when that was not read.
    pub created_on: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LiveRbacSnapshot {
    pub db_measured: bool,
    pub db_reason: Option<String>,
    pub identities: Vec<ObservedManagedIdentity>,
    pub role_assignments: Vec<ObservedRoleAssignment>,
    pub secrets: Option<vault::ObservedSecrets>,
    pub total_subscription_role_assignments: usize,
    pub per_subscription_role_counts: BTreeMap<String, usize>,
    pub role_assignments_truncated: bool,
    pub distinct_subscriptions: Vec<String>,
    pub last_synced_at_utc: Option<String>,
    pub snapshot_age_seconds: Option<i64>,
}

pub(super) fn resolve_azure_role_name(role_def_id: &str, explicit_name: &str) -> String {
    let trimmed_explicit = explicit_name.trim();
    if !trimmed_explicit.is_empty() && !trimmed_explicit.starts_with('/') {
        return trimmed_explicit.to_string();
    }
    if let Some(builtin) = super::part7_azure_scope::builtin_azure_role_name(role_def_id) {
        return builtin.to_string();
    }
    let guid = role_def_id
        .rsplit('/')
        .next()
        .unwrap_or(role_def_id)
        .trim()
        .to_ascii_lowercase();
    match guid.as_str() {
        "8e3af657-a8ff-443c-a75c-2fe8c4bcb635" => "Owner".to_string(),
        "b24988ac-6180-42a0-ab88-20f7382dd24c" => "Contributor".to_string(),
        "18d7d88d-d35e-4fb5-a5c3-7773c20a72d9" => "User Access Administrator".to_string(),
        "f58310d9-a9f6-439a-9e8d-f62e7b41a168" => {
            "Role Based Access Control Administrator".to_string()
        }
        "acdd72a7-3385-48ef-bd42-f606fba81ae7" => "Reader".to_string(),
        "43d0d8ad-25c7-4714-9337-8ba259a9fe05" => "Monitoring Reader".to_string(),
        "73c42c96-874c-492b-b04d-ab87d138a893" => "Log Analytics Reader".to_string(),
        "72fafb9e-0641-4937-9268-a91bfd8191a3" => "Cost Management Reader".to_string(),
        "7f951dda-4ed3-4680-a7ca-43fe172d538d" => "AcrPull".to_string(),
        "8311e382-0749-4cb8-b61a-304f252e45ec" => "AcrPush".to_string(),
        "4633458b-17de-408a-b874-0445c86b69e6" => "Key Vault Secrets User".to_string(),
        "b86a8fe4-44ce-4948-aee5-eccb2c155cd7" => "Key Vault Secrets Officer".to_string(),
        "5e0bd9bd-7b93-4f28-af87-19fc36ad61bd" => "Cognitive Services OpenAI User".to_string(),
        "a97b65f3-24c7-4388-baec-2e87135dc908" => "Cognitive Services User".to_string(),
        "25fbc0a9-bd7c-42a3-aa1a-3b75d497ee68" => "Cognitive Services Contributor".to_string(),
        "ba92f5b4-2d11-453d-a403-e96b0029c9fe" => "Storage Blob Data Contributor".to_string(),
        "2a2b9908-6ea1-4ae2-8e65-a410df84e7d1" => "Storage Blob Data Reader".to_string(),
        "b7e6dc6d-f1e8-4753-8033-0f276bb0955b" => "Storage Blob Data Owner".to_string(),
        "f526a384-b230-433a-b45c-95f59c4a2dec" => "Azure Event Hubs Data Owner".to_string(),
        "2b629674-e913-4c01-ae53-ef4638d8f975" => "Azure Event Hubs Data Sender".to_string(),
        "a638d3c7-ab3a-418d-83e6-5f17a39d4fde" => "Azure Event Hubs Data Receiver".to_string(),
        "4d97b98b-1d4f-4787-a291-c67834d212e7" => "Network Contributor".to_string(),
        "9980e02c-c2be-4d73-94e8-173b1dc7cf3c" => "Virtual Machine Contributor".to_string(),
        "4a9ae827-6dc8-4573-8ac7-8239d42aa03f" => "Tag Contributor".to_string(),
        "1e241071-0855-49ea-94dc-649edcd759de" => "EventGrid Contributor".to_string(),
        "4abbcc35-e782-43d8-92c5-2d3f1bd2253f" => {
            "Azure Kubernetes Service Cluster User Role".to_string()
        }
        "7f6c6a51-bcf8-42ba-9220-52d62157d7db" => {
            "Azure Kubernetes Service RBAC Reader".to_string()
        }
        "09976791-48a7-449e-bb21-39d1a415f350" => {
            "Communication and Email Service Owner".to_string()
        }
        "b50d9833-a0cb-478e-945f-707fcc997c13" => {
            "Disk Restore Operator".to_string()
        }
        "a001fd3d-188f-4b5d-821b-7da978bf7442" => "Cognitive Services OpenAI Contributor".to_string(),
        "358470bc-b998-42bd-ab17-a7e34c199c0f" => "Container Apps Contributor".to_string(),
        "4e3d2b60-56ae-4dc6-a233-09c8e5a82e68" => "Container Apps Jobs Contributor".to_string(),
        "577a9874-89fd-4f24-9dbd-b5034d0ad23a" => "Container Registry Data Importer and Data Reader".to_string(),
        "f1a07417-d97a-45cb-824c-7a7467783830" => "Managed Identity Operator".to_string(),
        "87a39d53-fc1b-424a-814c-f7e04687dc9e" => "Logic App Contributor".to_string(),
        "a235d3ee-5935-4cfb-8cc5-a3303ad5995e" => "Storage File Data SMB MI Admin".to_string(),
        other if !other.is_empty() => format!("Custom/Role ({other})"),
        _ => "Unknown Role".to_string(),
    }
}

pub(super) fn extract_subscription_from_arm_id(id: &str) -> String {
    let parts: Vec<&str> = id.split('/').collect();
    for pair in parts.windows(2) {
        if pair[0].eq_ignore_ascii_case("subscriptions") && !pair[1].is_empty() {
            return pair[1].to_string();
        }
    }
    String::new()
}

fn extract_rg_from_arm_id(id: &str) -> String {
    let parts: Vec<&str> = id.split('/').collect();
    for pair in parts.windows(2) {
        if (pair[0].eq_ignore_ascii_case("resourceGroups")
            || pair[0].eq_ignore_ascii_case("resource-group"))
            && !pair[1].is_empty()
        {
            return pair[1].to_string();
        }
    }
    String::new()
}

fn match_identity_to_manifest<'a>(
    mi: &ObservedManagedIdentity,
    entries: &'a [AzureIdentityEntry],
) -> Option<&'a str> {
    let name_lc = mi.name.to_ascii_lowercase();
    let comp_lc = mi.component_tag.to_ascii_lowercase();
    let vert_lc = mi.vertical_tag.to_ascii_lowercase();

    // 1. Longest-suffix / pool-prefix match FIRST across primary + additional suffixes
    //    so `-executor-shadow` beats `-executor` and `-devgw-executor` never collides with shared tags.
    let mut best: Option<(&str, usize)> = None;
    for entry in entries {
        if entry.identity_kind == "none" {
            continue;
        }
        for raw_suf in entry.all_match_suffixes() {
            let suf = raw_suf.to_ascii_lowercase();
            let matched = if let Some((start, end)) = suf.split_once('*') {
                name_lc.starts_with(start) && name_lc.ends_with(end)
            } else if suf.ends_with('-') {
                name_lc.contains(&suf)
            } else {
                name_lc.ends_with(&suf)
            };
            if matched {
                let score = suf.len();
                if best.map(|(_, prev)| score > prev).unwrap_or(true) {
                    best = Some((entry.id.as_str(), score));
                }
            }
        }
    }
    if let Some((id, _)) = best {
        return Some(id);
    }

    // 2. Exact unique component/vertical tag match fallback
    for entry in entries {
        if entry.identity_kind == "none" {
            continue;
        }
        if entry.match_tags.iter().any(|t| {
            let t_lc = t.to_ascii_lowercase();
            (!comp_lc.is_empty() && comp_lc == t_lc) || (!vert_lc.is_empty() && vert_lc == t_lc)
        }) {
            return Some(entry.id.as_str());
        }
    }

    None
}

/// The identities that share the reading of the subscriptions.
const READER_POOL: &str = "arg-uami-pool";

/// The resource group of an identity, which stands for one installation. Stored IDs hide the subscription
/// but keep it apart.
pub(super) fn installation_of(mi: &ObservedManagedIdentity) -> String {
    let id = mi.resource_id.to_ascii_lowercase();
    match id.split_once("/providers/") {
        Some((place, _)) if !place.is_empty() => place.to_string(),
        _ => format!("{}/{}", mi.subscription_id, mi.resource_group).to_ascii_lowercase(),
    }
}

pub(super) fn role_satisfies_expected(actual_role: &str, expected_role: &str) -> bool {
    let act = actual_role.trim().to_ascii_lowercase();
    let exp = expected_role.trim().to_ascii_lowercase();
    // A custom role of FDAI can carry the resource group in its name: "FDAI ... (rg-name)".
    if act == exp || act.strip_prefix(exp.as_str()).is_some_and(|rest| exp.starts_with("fdai ") && rest.starts_with(" (")) {
        return true;
    }
    if act.starts_with("fdai reader")
        && matches!(
            exp.as_str(),
            "reader"
                | "monitoring reader"
                | "log analytics reader"
                | "cost management reader"
                | "fdai reader v1"
        )
    {
        return true;
    }
    if act.starts_with("fdai operator") && matches!(exp.as_str(), "fdai operator v1" | "reader") {
        return true;
    }
    if act.starts_with("fdai contributor")
        && matches!(exp.as_str(), "fdai contributor v1" | "fdai operator v1")
    {
        return true;
    }
    // These custom roles end with a suffix of the installation.
    ["fdai vm forensic snapshot reader", "fdai vm task runner", "fdai db restore drill operator"]
        .iter()
        .any(|role| exp == *role && act.starts_with(role))
}

fn is_forbidden_role_hit(entry: &AzureIdentityEntry, ra: &ObservedRoleAssignment) -> bool {
    let role_lc = ra.role_name.to_ascii_lowercase();
    for forbidden in &entry.forbidden_roles {
        if role_lc == forbidden.to_ascii_lowercase() {
            return true;
        }
    }
    // Additional guard for deploy-runner: subscription-wide Contributor or UAA is forbidden
    if entry.id == "deploy-runner" {
        let is_sub_scope = !ra.scope.to_ascii_lowercase().contains("/resourcegroups/")
            && ra.scope.to_ascii_lowercase().starts_with("/subscriptions/");
        if is_sub_scope && matches!(role_lc.as_str(), "contributor" | "user access administrator") {
            return true;
        }
    }
    false
}

pub(super) async fn fetch_live_rbac_snapshot(state: &AppState) -> LiveRbacSnapshot {
    if !state.db.is_configured() {
        return LiveRbacSnapshot {
            db_measured: false,
            db_reason: Some(
                "PostgreSQL ontology store is not configured; showing blueprint manifest only."
                    .to_string(),
            ),
            ..Default::default()
        };
    }

    let mi_sql = "SELECT \
        COALESCE(id, ''), \
        COALESCE(NULLIF(trim(properties->>'name'), ''), NULLIF(trim(properties->'properties'->>'name'), ''), ''), \
        COALESCE(NULLIF(trim(properties->>'subscriptionId'), ''), ''), \
        COALESCE(NULLIF(trim(properties->>'resourceGroup'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'principalId'), ''), \
                 NULLIF(trim(properties->'properties'->>'principalId'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'clientId'), ''), \
                 NULLIF(trim(properties->'properties'->>'clientId'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'tags'->>'fdai:component'), ''), \
                 NULLIF(trim(properties->'properties'->'tags'->>'fdai:component'), ''), \
                 NULLIF(trim(properties->'tags'->>'fdai_component'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'tags'->>'fdai:vertical'), ''), \
                 NULLIF(trim(properties->'properties'->'tags'->>'fdai:vertical'), ''), ''), \
        COALESCE((SELECT lower(g.properties->'properties'->'tags'->>'fdai_reader_group') FROM ontology_resource g \
                  WHERE g.object_type = 'Resource' AND g.properties->>'type' = 'resource-group' \
                    AND g.id = split_part(ontology_resource.id, '/providers/', 1)), '') \
        FROM ontology_resource \
        WHERE object_type = 'Resource' AND properties->>'type' = 'managed-identity' \
        ORDER BY 2 \
        LIMIT 2000";

    let ra_sql = "SELECT \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'principalId'), ''), \
                 NULLIF(trim(properties->'properties'->>'principalId'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'principalType'), ''), \
                 NULLIF(trim(properties->'properties'->>'principalType'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'roleDefinitionId'), ''), \
                 NULLIF(trim(properties->'properties'->>'roleDefinitionId'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'roleDefinitionName'), ''), \
                 NULLIF(trim(properties->'properties'->>'roleDefinitionName'), ''), \
                 NULLIF(trim(properties->'properties'->'properties'->'fdaiObservedSettings'->>'role_name'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'scope'), ''), \
                 NULLIF(trim(properties->'properties'->>'scope'), ''), ''), \
        lower(COALESCE(properties->>'name', '')), \
        COALESCE(properties->'properties'->'properties'->>'createdOn', properties->'properties'->>'createdOn', '') \
        FROM ontology_resource \
        WHERE object_type = 'Resource' AND properties->>'type' = 'authorization.role-assignment' \
          AND lower(COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'principalId'), ''), \
                             NULLIF(trim(properties->'properties'->>'principalId'), ''), '')) IN ( \
              SELECT lower(COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'principalId'), ''), \
                                    NULLIF(trim(properties->'properties'->>'principalId'), ''), '')) \
              FROM ontology_resource \
              WHERE object_type = 'Resource' AND properties->>'type' = 'managed-identity' \
              UNION ALL \
              SELECT lower(properties->'properties'->'tags'->>'fdai_reader_group') FROM ontology_resource \
              WHERE object_type = 'Resource' AND properties->>'type' = 'resource-group' \
                AND properties->'properties'->'tags'->>'fdai_reader_group' IS NOT NULL \
          ) \
        LIMIT 10000";

    let sub_count_sql = "SELECT \
        lower(COALESCE(NULLIF(substring(COALESCE(properties->'properties'->'properties'->>'scope', properties->'properties'->>'scope', '') from '(?i)/subscriptions/([^/]+)'), ''), '')), \
        count(*)::text \
        FROM ontology_resource \
        WHERE object_type = 'Resource' AND properties->>'type' = 'authorization.role-assignment' \
        GROUP BY 1";

    // A row keeps its time while nothing changes, so the last complete scan says when this was checked.
    let fresh_sql = "SELECT \
        COALESCE(to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), ''), \
        COALESCE(FLOOR(EXTRACT(EPOCH FROM (now() - at)))::bigint::text, '') \
        FROM (SELECT GREATEST((SELECT max(updated_at) FROM ontology_resource \
             WHERE object_type = 'Resource' AND properties->>'type' IN ('managed-identity', 'authorization.role-assignment')), \
            (SELECT (value->'deep_scan'->>'observed_at')::timestamptz FROM state_kv WHERE key = 'observation-campaign:source:inventory' AND value->'deep_scan'->>'status' = 'healthy')) AS at) checked";

    let (mi_res, ra_res, cnt_res, fresh_res, secrets) = tokio::join!(
        state.db.query_single_readonly(mi_sql),
        state.db.query_single_readonly(ra_sql),
        state.db.query_single_readonly(sub_count_sql),
        state.db.query_single_readonly(fresh_sql),
        vault::read_secrets(state),
    );

    let (mi_tbl, ra_tbl) = match (mi_res, ra_res) {
        (Ok(m), Ok(r)) => (m, r),
        (Err(e), _) | (_, Err(e)) => {
            return LiveRbacSnapshot {
                db_measured: false,
                db_reason: Some(format!(
                    "Unable to query ontology_resource RBAC snapshot ({e}); showing blueprint manifest."
                )),
                ..Default::default()
            };
        }
    };

    let cell = |row: &[Option<String>], idx: usize| -> String {
        row.get(idx)
            .and_then(|o| o.as_deref())
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };

    let mut subs = BTreeSet::new();
    let mut identities = Vec::with_capacity(mi_tbl.rows.len());
    for row in mi_tbl.rows {
        let resource_id = cell(&row, 0);
        let name = cell(&row, 1);
        let mut sub_id = cell(&row, 2);
        if sub_id.is_empty() {
            sub_id = extract_subscription_from_arm_id(&resource_id);
        }
        let mut rg = cell(&row, 3);
        if rg.is_empty() {
            rg = extract_rg_from_arm_id(&resource_id);
        }
        if !sub_id.is_empty() {
            subs.insert(sub_id.clone());
        }
        identities.push(ObservedManagedIdentity {
            resource_id,
            name,
            subscription_id: sub_id,
            resource_group: rg,
            principal_id: cell(&row, 4),
            client_id: cell(&row, 5),
            component_tag: cell(&row, 6),
            vertical_tag: cell(&row, 7),
            reader_group: Some(cell(&row, 8)).filter(|id| crate::account_profile::is_uuid(id)).unwrap_or_default(),
        });
    }

    let mut role_assignments = Vec::with_capacity(ra_tbl.rows.len());
    // An assignment on a management group is stored once for every subscription below it.
    let mut seen_assignments = BTreeSet::new();
    let read_assignments = ra_tbl.rows.len();
    for row in ra_tbl.rows {
        let pid = cell(&row, 0);
        let ptype = cell(&row, 1);
        let rdef = cell(&row, 2);
        let rname_raw = cell(&row, 3);
        let scope = cell(&row, 4);
        let sub_id = extract_subscription_from_arm_id(&scope);
        if !sub_id.is_empty() {
            subs.insert(sub_id);
        }
        let name = cell(&row, 5);
        if !seen_assignments.insert(format!("{scope}|{pid}|{rdef}|{name}").to_ascii_lowercase()) {
            continue;
        }
        let role_name = resolve_azure_role_name(&rdef, &rname_raw);
        role_assignments.push(ObservedRoleAssignment {
            principal_id: pid,
            principal_type: ptype,
            role_definition_id: rdef,
            role_name,
            scope,
            name,
            created_on: cell(&row, 6),
        });
    }

    let mut per_sub_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_ra = 0usize;
    if let Ok(tbl) = cnt_res {
        for row in tbl.rows {
            let sub = cell(&row, 0);
            let cnt = cell(&row, 1).parse::<usize>().unwrap_or(0);
            total_ra += cnt;
            if !sub.is_empty() {
                subs.insert(sub.clone());
                *per_sub_counts.entry(sub).or_default() += cnt;
            }
        }
    } else {
        total_ra = role_assignments.len();
    }
    let mut last_synced_at_utc: Option<String> = None;
    let mut snapshot_age_seconds: Option<i64> = None;
    if let Ok(tbl) = fresh_res {
        if let Some(row) = tbl.rows.first() {
            let ts = cell(row, 0);
            if !ts.is_empty() {
                last_synced_at_utc = Some(ts);
            }
            let age_str = cell(row, 1);
            if let Ok(age) = age_str.parse::<i64>() {
                snapshot_age_seconds = Some(age.max(0));
            }
        }
    }

    let truncated = read_assignments >= 10_000;

    LiveRbacSnapshot {
        db_measured: true,
        db_reason: None,
        identities,
        role_assignments,
        secrets,
        total_subscription_role_assignments: total_ra,
        per_subscription_role_counts: per_sub_counts,
        role_assignments_truncated: truncated,
        distinct_subscriptions: subs.into_iter().collect(),
        last_synced_at_utc,
        snapshot_age_seconds,
    }
}

#[cfg(test)]
pub(super) fn build_deployment_identities_payload(
    manifest: &AzureIdentityManifest,
    snapshot: &LiveRbacSnapshot,
    mode: &str,
    category_filter: Option<&str>,
    subscription_filter: Option<&str>,
) -> Value {
    build_deployment_identities_payload_filtered(
        manifest,
        snapshot,
        mode,
        category_filter,
        subscription_filter,
        None,
        None,
    )
}

pub(super) fn build_deployment_identities_payload_filtered(
    manifest: &AzureIdentityManifest,
    snapshot: &LiveRbacSnapshot,
    mode: &str,
    category_filter: Option<&str>,
    subscription_filter: Option<&str>,
    status_filter: Option<&str>,
    query_filter: Option<&str>,
) -> Value {
    let effective_mode = if mode.eq_ignore_ascii_case("blueprint") {
        "blueprint"
    } else {
        "live"
    };
    let sub_filter_lc = subscription_filter
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_ascii_lowercase);
    let cat_filter_lc = category_filter
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_ascii_lowercase);
    let status_filter_lc = status_filter
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all")
        .map(str::to_ascii_lowercase);
    let q_filter_lc = query_filter
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    // Index all role assignments by principal_id (unfiltered first for subscription backfill)
    let mut ra_all_by_principal: BTreeMap<String, Vec<&ObservedRoleAssignment>> = BTreeMap::new();
    let mut ra_by_principal: BTreeMap<String, Vec<&ObservedRoleAssignment>> = BTreeMap::new();
    let mut all_subs_set: BTreeSet<String> = snapshot
        .distinct_subscriptions
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    for ra in &snapshot.role_assignments {
        let ra_sub = extract_subscription_from_arm_id(&ra.scope).to_ascii_lowercase();
        if !ra_sub.is_empty() {
            all_subs_set.insert(ra_sub.clone());
        }
        if !ra.principal_id.is_empty() {
            let pid_lc = ra.principal_id.to_ascii_lowercase();
            ra_all_by_principal.entry(pid_lc.clone()).or_default().push(ra);
            if let Some(ref sf) = sub_filter_lc {
                if !ra_sub.is_empty() && ra_sub != *sf {
                    continue;
                }
            }
            ra_by_principal.entry(pid_lc).or_default().push(ra);
        }
    }

    // Map observed MIs to manifest entries with subscription_id backfill
    let mut matched_by_entry: BTreeMap<&str, Vec<&ObservedManagedIdentity>> = BTreeMap::new();
    let mut unmatched_fdai: Vec<Value> = Vec::new();
    let mut unmatched_high_priv_count = 0usize;
    let mut unmatched_fingerprint: Vec<String> = Vec::new();

    for mi in &snapshot.identities {
        let pid_lc = mi.principal_id.to_ascii_lowercase();
        let all_mi_ras = ra_all_by_principal.get(&pid_lc).map(Vec::as_slice).unwrap_or(&[]);
        let (backfilled_sub, observed_subs) = audit::resolve_mi_subscriptions(mi, all_mi_ras);
        for s in &observed_subs {
            all_subs_set.insert(s.clone());
        }
        if let Some(ref sf) = sub_filter_lc {
            let matches_sub = if !observed_subs.is_empty() {
                observed_subs.iter().any(|s| s == sf)
            } else if !backfilled_sub.is_empty() {
                backfilled_sub == *sf
            } else {
                true
            };
            if !matches_sub {
                continue;
            }
        }
        if let Some(entry_id) = match_identity_to_manifest(mi, &manifest.identities) {
            matched_by_entry.entry(entry_id).or_default().push(mi);
        } else {
            let name_lc = mi.name.to_ascii_lowercase();
            if name_lc.contains("fdai") || !mi.component_tag.is_empty() {
                let roles: Vec<String> = ra_by_principal
                    .get(&pid_lc)
                    .map(|list| {
                        list.iter()
                            .map(|r| r.role_name.clone())
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect()
                    })
                    .unwrap_or_default();
                let (risk_level, high_priv_roles) = audit::classify_unmatched_mi_risk(&roles);
                if risk_level == "critical" {
                    unmatched_high_priv_count += 1;
                }
                unmatched_fingerprint.push(format!("{}:{}:{}", mi.name, risk_level, roles.join(",")));
                let verify_cli = if !mi.principal_id.is_empty() {
                    format!(
                        "az role assignment list --assignee \"{}\" --all -o table",
                        mi.principal_id
                    )
                } else {
                    format!("az identity list --query \"[?name=='{}']\" -o table", mi.name)
                };
                unmatched_fdai.push(json!({
                    "name": mi.name,
                    "resource_id": mi.resource_id,
                    "subscription_id": backfilled_sub,
                    "observed_subscriptions": observed_subs,
                    "resource_group": mi.resource_group,
                    "principal_id": mi.principal_id,
                    "client_id": mi.client_id,
                    "observed_roles": roles,
                    "risk_level": risk_level,
                    "high_privilege_roles": high_priv_roles,
                    "verify_cli": verify_cli,
                }));
            }
        }
    }

    unmatched_fdai.sort_by(|a, b| {
        let rank = |v: &Value| match v.get("risk_level").and_then(Value::as_str) {
            Some("critical") => 0u8,
            Some("warning") => 1u8,
            _ => 2u8,
        };
        rank(a).cmp(&rank(b)).then_with(|| {
            a.get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .cmp(b.get("name").and_then(Value::as_str).unwrap_or(""))
        })
    });

    let mut verified_count = 0usize;
    let mut missing_roles_count = 0usize;
    let mut over_privileged_count = 0usize;
    let mut scope_escalated_count = 0usize;
    let mut high_scope_escalation_count = 0usize;
    let mut medium_scope_escalation_count = 0usize;
    let mut unexpected_roles_count = 0usize;
    let mut alert_identities_count = 0usize;
    let mut not_deployed_count = 0usize;
    let mut not_measured_count = 0usize;
    let mut no_identity_count = 0usize;
    let mut observed_fdai_mi_count = 0usize;
    let mut console_swa_observed_count = 0usize;
    let mut identity_status_fingerprint: Vec<String> = Vec::new();
    let mut all_rows: Vec<Value> = Vec::new();

    // Two installations never share a verdict: each resource group with matching identities is judged alone.
    let judged = manifest.identities.iter().flat_map(|entry| {
        let mut places: BTreeMap<String, Vec<&ObservedManagedIdentity>> = BTreeMap::new();
        for mi in matched_by_entry.get(entry.id.as_str()).into_iter().flatten() {
            places.entry(installation_of(mi)).or_default().push(mi);
        }
        if places.is_empty() {
            places.insert(String::new(), Vec::new());
        }
        let several = places.len() > 1;
        places.into_iter().map(move |(place, matched)| (entry, several.then_some(place), matched))
    });
    for (entry, place, matched) in judged {
        observed_fdai_mi_count += matched.len();
        if entry.identity_kind == "none" {
            console_swa_observed_count += matched.len();
        }

        let mut actual_assignments: Vec<Value> = Vec::new();
        let mut actual_role_names: BTreeSet<String> = BTreeSet::new();
        let mut forbidden_hits: Vec<Value> = Vec::new();
        let mut observed_instances: Vec<Value> = Vec::new();
        let mut ra_pairs: Vec<(&ObservedRoleAssignment, bool)> = Vec::new();
        let mut without_any_role: Vec<&str> = Vec::new();

        for mi in &matched {
            let pid_lc = mi.principal_id.to_ascii_lowercase();
            let mut mi_ras = ra_by_principal.get(&pid_lc).cloned().unwrap_or_default();
            let own = mi_ras.len();
            if entry.id == READER_POOL && !mi.reader_group.is_empty() {
                mi_ras.extend(ra_by_principal.get(&mi.reader_group).into_iter().flatten().copied());
            }
            if mi_ras.is_empty() {
                without_any_role.push(mi.name.as_str());
            }
            let (backfilled_sub, observed_subs) = audit::resolve_mi_subscriptions(mi, &mi_ras);
            let mut mi_roles_vec = Vec::new();
            for (index, ra) in mi_ras.into_iter().enumerate() {
                let via_group = index >= own;
                actual_role_names.insert(ra.role_name.clone());
                let is_forbidden = is_forbidden_role_hit(entry, ra);
                ra_pairs.push((ra, is_forbidden));
                if is_forbidden {
                    forbidden_hits.push(json!({
                        "role_name": ra.role_name,
                        "scope": ra.scope,
                        "principal_id": ra.principal_id,
                    }));
                }
                mi_roles_vec.push(json!({
                    "role_name": ra.role_name,
                    "scope": ra.scope,
                    "forbidden": is_forbidden,
                    "via_group": via_group,
                }));
                actual_assignments.push(json!({
                    "mi_name": mi.name,
                    "principal_id": ra.principal_id,
                    "principal_type": ra.principal_type,
                    "role_definition_id": ra.role_definition_id,
                    "role_name": ra.role_name,
                    "scope": ra.scope,
                    "forbidden": is_forbidden,
                }));
            }
            observed_instances.push(json!({
                "name": mi.name,
                "resource_id": mi.resource_id,
                "subscription_id": backfilled_sub,
                "observed_subscriptions": observed_subs,
                "resource_group": mi.resource_group,
                "principal_id": mi.principal_id,
                "client_id": mi.client_id,
                "roles": mi_roles_vec,
            }));
        }

        // An installation without a Key Vault keeps no secret there, so its identities need no role on one.
        let mut entry = std::borrow::Cow::Borrowed(entry);
        let missing_secrets = snapshot.secrets.as_ref().filter(|_| effective_mode == "live" && entry.id.starts_with("installed-"))
            .and_then(|secrets| vault::judge(secrets, &mut entry, &matched, &ra_all_by_principal, &actual_role_names));
        let entry = entry.as_ref();

        let scope_escalations = if effective_mode == "live" && snapshot.db_measured && !matched.is_empty() {
            audit::evaluate_scope_escalations(entry, &ra_pairs)
        } else {
            Vec::new()
        };
        let unexpected_roles = if effective_mode == "live" && snapshot.db_measured && !matched.is_empty() {
            audit::evaluate_unexpected_roles(entry, &ra_pairs)
        } else {
            Vec::new()
        };
        let partial_subscription_gaps = if effective_mode == "live" && snapshot.db_measured && !matched.is_empty() {
            audit::evaluate_per_subscription_gaps(entry, &ra_pairs)
        } else {
            Vec::new()
        };

        let mut missing_required_roles: Vec<String> = Vec::new();
        if !matched.is_empty() {
            for exp in &entry.expected_roles {
                if exp.optional_flag.is_some() {
                    continue;
                }
                let satisfied = match &missing_secrets {
                    Some(missing) if exp.scope_kind == vault::VAULT_SCOPE_KIND => missing.is_empty(),
                    _ => actual_role_names.iter().any(|act| role_satisfies_expected(act, &exp.role_name)),
                };
                // In the reader pool every identity needs the role, or its queries fail.
                if !satisfied || (entry.id == READER_POOL && !without_any_role.is_empty()) {
                    missing_required_roles.push(exp.role_name.clone());
                }
            }
            for gap in &partial_subscription_gaps {
                let short_sub = &gap.subscription_id[..gap.subscription_id.len().min(8)];
                for role in &gap.missing_roles {
                    let entry_label = format!("{role} (sub:{short_sub})");
                    if !missing_required_roles.contains(&entry_label) {
                        missing_required_roles.push(entry_label);
                    }
                }
            }
        }

        let actionable_scope_esc = audit::has_actionable_scope_escalation(&scope_escalations);
        let has_high_esc = scope_escalations.iter().any(|e| e.severity == "high");
        let has_med_esc = scope_escalations.iter().any(|e| e.severity == "medium");
        if actionable_scope_esc {
            scope_escalated_count += 1;
            if has_high_esc {
                high_scope_escalation_count += 1;
            } else if has_med_esc {
                medium_scope_escalation_count += 1;
            }
        }
        if !unexpected_roles.is_empty() {
            unexpected_roles_count += 1;
        }

        let verification_status = if entry.identity_kind == "none" {
            no_identity_count += 1;
            "no_identity_required"
        } else if effective_mode == "blueprint" || !snapshot.db_measured {
            not_measured_count += 1;
            "not_measured"
        } else if matched.is_empty() {
            not_deployed_count += 1;
            "not_deployed"
        } else if !forbidden_hits.is_empty() {
            over_privileged_count += 1;
            "over_privileged"
        } else if actionable_scope_esc {
            "scope_escalated"
        } else if !missing_required_roles.is_empty() {
            missing_roles_count += 1;
            "missing_roles"
        } else if !unexpected_roles.is_empty() {
            "unexpected_roles"
        } else {
            verified_count += 1;
            "verified"
        };

        if matches!(
            verification_status,
            "over_privileged" | "scope_escalated" | "missing_roles" | "unexpected_roles"
        ) {
            alert_identities_count += 1;
        }
        if verification_status == "scope_escalated" && !missing_required_roles.is_empty() {
            missing_roles_count += 1;
        }

        identity_status_fingerprint.push(format!(
            "{}:{}:m{}:e{}:u{}",
            entry.id,
            verification_status,
            missing_required_roles.len(),
            scope_escalations.len(),
            unexpected_roles.len()
        ));

        let unique_pids: Vec<String> = observed_instances
            .iter()
            .filter_map(|o| o.get("principal_id").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
        let verify_cli = if !unique_pids.is_empty() {
            let cmds: Vec<String> = unique_pids
                .iter()
                .take(3)
                .map(|pid| format!("az role assignment list --assignee {pid} --all -o table"))
                .collect();
            if unique_pids.len() > 3 {
                format!("{}\n# (+{} more observed Managed Identities)", cmds.join("\n"), unique_pids.len() - 3)
            } else {
                cmds.join("\n")
            }
        } else if entry.identity_kind == "none" {
            "# No Managed Identity attached to Console Static Web App".to_string()
        } else {
            let token = entry.match_suffix.trim_start_matches('-');
            let filter_tok = if token.is_empty() { entry.id.as_str() } else { token };
            format!(
                "az identity list --query \"[?contains(name, '{filter_tok}')].{{name:name,principalId:principalId,rg:resourceGroup}}\" -o table"
            )
        };

        let mut role_diff_rows = audit::build_role_diff_rows(
            entry,
            &ra_pairs,
            &scope_escalations,
            &unexpected_roles,
        );
        if let Some(missing) = &missing_secrets {
            for row in role_diff_rows.iter_mut().filter(|r| r["kind"] == "expected" && r["expected_scope_kind"] == vault::VAULT_SCOPE_KIND && r["optional_flag"].is_null()) {
                row["status"] = json!(if missing.is_empty() { "satisfied" } else { "missing_required" });
            }
        }
        let remediation_cli = audit::build_remediation_cli(
            entry,
            &forbidden_hits,
            &scope_escalations,
            &missing_required_roles,
            &unexpected_roles,
        );

        all_rows.push(json!({
            "id": place.as_ref().map_or_else(|| entry.id.clone(), |place| format!("{}@{place}", entry.id)),
            "entry_id": entry.id,
            "installation": matched.first().map(|mi| mi.resource_group.clone()),
            "identities_without_role": without_any_role,
            "name_pattern": entry.name_pattern,
            "category": entry.category,
            "identity_kind": entry.identity_kind,
            "display_name_ko": entry.display_name_ko,
            "display_name_en": entry.display_name_en,
            "summary_ko": entry.summary_ko,
            "summary_en": entry.summary_en,
            "terraform_module": entry.terraform_module,
            "enable_flag": entry.enable_flag,
            "default_enabled": entry.default_enabled,
            "allows_target_write": entry.allows_target_write,
            "assigned_agents": entry.assigned_agents,
            "expected_roles": entry.expected_roles,
            "forbidden_roles": entry.forbidden_roles,
            "separation_rationale_ko": entry.separation_rationale_ko,
            "separation_rationale_en": entry.separation_rationale_en,
            "verification_status": verification_status,
            "observed_count": observed_instances.len(),
            "observed_instances": observed_instances,
            "actual_assignments": actual_assignments,
            "missing_required_roles": missing_required_roles,
            "missing_secrets": missing_secrets.unwrap_or_default(),
            "forbidden_hits": forbidden_hits,
            "scope_escalations": scope_escalations,
            "unexpected_roles": unexpected_roles,
            "partial_subscription_gaps": partial_subscription_gaps,
            "role_diff_rows": role_diff_rows,
            "verify_cli": verify_cli,
            "remediation_cli": remediation_cli,
        }));
    }

    let limit_u32 = manifest.azure_subscription_role_assignment_limit.max(1);
    let limit = limit_u32 as f64;
    let mut per_sub_rows: Vec<Value> = Vec::new();
    let mut scoped_total_ra: usize = 0;
    let mut max_sub_ra: usize = 0;
    let mut max_sub_id: Option<String> = None;

    if snapshot.db_measured {
        if !snapshot.per_subscription_role_counts.is_empty() {
            for (sub_id, &cnt) in &snapshot.per_subscription_role_counts {
                if let Some(ref sf) = sub_filter_lc {
                    if sub_id.to_ascii_lowercase() != *sf {
                        continue;
                    }
                }
                scoped_total_ra += cnt;
                if cnt >= max_sub_ra {
                    max_sub_ra = cnt;
                    max_sub_id = Some(sub_id.clone());
                }
                let sub_pct = ((cnt as f64 / limit) * 1000.0).round() / 10.0;
                per_sub_rows.push(json!({
                    "subscription_id": sub_id,
                    "count": cnt,
                    "limit": limit_u32,
                    "utilization_pct": sub_pct,
                }));
            }
        } else {
            scoped_total_ra = snapshot.total_subscription_role_assignments;
            max_sub_ra = scoped_total_ra;
        }
    }
    let util_pct = if snapshot.db_measured {
        Some(((max_sub_ra as f64 / limit) * 1000.0).round() / 10.0)
    } else {
        None
    };

    let manifest_digest = azure_identity_manifest_digest_hex(EMBEDDED_AZURE_IDENTITY_MANIFEST_JSON);
    let readiness = audit::evaluate_deployment_readiness(&audit::ReadinessInputs {
        effective_mode: effective_mode.to_string(),
        db_measured: snapshot.db_measured,
        manifest_digest: manifest_digest.clone(),
        last_synced_at_utc: snapshot.last_synced_at_utc.clone(),
        age_seconds: snapshot.snapshot_age_seconds,
        console_swa_observed_count,
        over_privileged_count,
        missing_roles_count,
        scope_escalated_count,
        high_scope_escalation_count,
        medium_scope_escalation_count,
        unexpected_roles_count,
        unmatched_high_priv_count,
        max_subscription_util_pct: util_pct.unwrap_or(0.0),
        max_subscription_role_assignments: max_sub_ra,
        role_assignment_limit: limit_u32,
        role_assignments_truncated: snapshot.role_assignments_truncated,
        identity_status_fingerprint,
        unmatched_fingerprint,
    });

    let matrix_subs: BTreeSet<String> = if let Some(ref sf) = sub_filter_lc {
        all_subs_set.iter().filter(|s| *s == sf).cloned().collect()
    } else {
        all_subs_set.clone()
    };
    let per_subscription_matrix = if snapshot.db_measured && effective_mode == "live" {
        audit::build_per_subscription_matrix(
            &matrix_subs,
            &snapshot.per_subscription_role_counts,
            limit_u32,
            &all_rows,
            &unmatched_fdai,
        )
    } else {
        Vec::new()
    };

    // Apply presentation filters (category, status, q) while preserving global KPI & matrix integrity
    let rows: Vec<Value> = all_rows
        .into_iter()
        .filter(|row| {
            let status = row
                .get("verification_status")
                .and_then(Value::as_str)
                .unwrap_or("");
            let cat = row.get("category").and_then(Value::as_str).unwrap_or("");
            if let Some(ref cf) = cat_filter_lc {
                let ok = if cf == "alerts_only" {
                    matches!(
                        status,
                        "missing_roles" | "over_privileged" | "scope_escalated" | "unexpected_roles"
                    )
                } else {
                    cat.eq_ignore_ascii_case(cf)
                };
                if !ok {
                    return false;
                }
            }
            if let Some(ref sf) = status_filter_lc {
                let ok = if sf == "alerts" {
                    matches!(
                        status,
                        "missing_roles" | "over_privileged" | "scope_escalated" | "unexpected_roles"
                    )
                } else {
                    status.eq_ignore_ascii_case(sf)
                };
                if !ok {
                    return false;
                }
            }
            if let Some(ref q) = q_filter_lc {
                let mut parts: Vec<&str> = Vec::new();
                for k in ["id", "display_name_ko", "display_name_en", "name_pattern", "category"] {
                    if let Some(v) = row.get(k).and_then(Value::as_str) {
                        parts.push(v);
                    }
                }
                if let Some(arr) = row.get("assigned_agents").and_then(Value::as_array) {
                    parts.extend(arr.iter().filter_map(Value::as_str));
                }
                if let Some(arr) = row.get("expected_roles").and_then(Value::as_array) {
                    parts.extend(arr.iter().filter_map(|r| r.get("role_name").and_then(Value::as_str)));
                }
                if let Some(arr) = row.get("actual_assignments").and_then(Value::as_array) {
                    parts.extend(arr.iter().filter_map(|r| r.get("role_name").and_then(Value::as_str)));
                }
                if let Some(arr) = row.get("observed_instances").and_then(Value::as_array) {
                    for inst in arr {
                        for k in ["name", "principal_id", "resource_group", "subscription_id"] {
                            if let Some(v) = inst.get(k).and_then(Value::as_str) {
                                parts.push(v);
                            }
                        }
                    }
                }
                let hay = parts.join(" ").to_ascii_lowercase();
                if !hay.contains(q) {
                    return false;
                }
            }
            true
        })
        .collect();

    let distinct_subs_vec: Vec<String> = all_subs_set.into_iter().collect();

    json!({
        "manifest_id": manifest.manifest_id,
        "schema_version": manifest.schema_version,
        "manifest_digest": manifest_digest,
        "mode": effective_mode,
        "db_measured": snapshot.db_measured,
        "db_reason": snapshot.db_reason,
        "direct_infra_mutation_blocked": true,
        "readiness_verdict": readiness.readiness_verdict,
        "posture_score_100": readiness.posture_score_100,
        "evidence_freshness": readiness.evidence_freshness,
        "security_invariants": readiness.security_invariants,
        "audit_digest_sha256": readiness.audit_digest_sha256,
        "per_subscription_matrix": per_subscription_matrix,
        "categories": manifest.categories,
        "summary": {
            "total_manifest_identities": manifest.identities.len(),
            "filtered_identities": rows.len(),
            "observed_fdai_mi_count": observed_fdai_mi_count,
            "verified_count": verified_count,
            "missing_roles_count": missing_roles_count,
            "over_privileged_count": over_privileged_count,
            "scope_escalated_count": scope_escalated_count,
            "unexpected_roles_count": unexpected_roles_count,
            "alert_identities_count": alert_identities_count,
            "not_deployed_count": not_deployed_count,
            "not_measured_count": not_measured_count,
            "no_identity_count": no_identity_count,
            "unmatched_fdai_count": unmatched_fdai.len(),
            "unmatched_high_priv_count": unmatched_high_priv_count,
            "readiness_verdict": readiness.readiness_verdict,
            "posture_score_100": readiness.posture_score_100,
            "distinct_subscriptions": distinct_subs_vec,
            "total_subscription_role_assignments": if snapshot.db_measured { json!(scoped_total_ra) } else { Value::Null },
            "max_subscription_role_assignments": if snapshot.db_measured { json!(max_sub_ra) } else { Value::Null },
            "max_subscription_id": if snapshot.db_measured { json!(max_sub_id) } else { Value::Null },
            "per_subscription_role_counts": per_sub_rows,
            "role_assignments_truncated": snapshot.role_assignments_truncated,
            "role_assignment_limit": limit_u32,
            "role_assignment_utilization_pct": util_pct,
        },
        "identities": rows,
        "unmatched_fdai_identities": unmatched_fdai,
    })
}

fn csv_escape_safe(raw: &str) -> String {
    let trimmed_start = raw.trim_start();
    let neutralized = if trimmed_start.starts_with('=')
        || trimmed_start.starts_with('+')
        || trimmed_start.starts_with('-')
        || trimmed_start.starts_with('@')
        || raw.starts_with('\t')
        || raw.starts_with('\r')
    {
        format!("'{raw}")
    } else {
        raw.to_string()
    };
    let escaped = neutralized.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

pub(super) fn render_identities_csv(payload: &Value) -> String {
    let verdict = payload
        .get("readiness_verdict")
        .and_then(Value::as_str)
        .unwrap_or("");
    let score = payload
        .get("posture_score_100")
        .and_then(Value::as_u64)
        .map(|v| v.to_string())
        .unwrap_or_default();
    let digest = payload
        .get("audit_digest_sha256")
        .and_then(Value::as_str)
        .unwrap_or("");
    let mut lines = vec![
        "id,display_name_ko,display_name_en,name_pattern,category,identity_kind,allows_target_write,enable_flag,terraform_module,verification_status,observed_principal_ids,expected_roles,observed_roles,missing_required_roles,forbidden_hits,scope_escalations,unexpected_roles,risk_level,readiness_verdict,posture_score_100,audit_digest_sha256".to_string()
    ];
    if let Some(items) = payload.get("identities").and_then(Value::as_array) {
        for item in items {
            let s = |k: &str| item.get(k).and_then(Value::as_str).unwrap_or("");
            let write_flag = item
                .get("allows_target_write")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let obs_pids = item
                .get("observed_instances")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|i| i.get("principal_id").and_then(Value::as_str))
                        .filter(|p| !p.is_empty())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            let exp_roles = item
                .get("expected_roles")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|r| {
                            let rn = r.get("role_name").and_then(Value::as_str)?;
                            let sc = r.get("scope_kind").and_then(Value::as_str).unwrap_or("");
                            Some(format!("{rn} ({sc})"))
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            let obs_roles = item
                .get("actual_assignments")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|r| r.get("role_name").and_then(Value::as_str))
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            let missing = item
                .get("missing_required_roles")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            let forbidden = item
                .get("forbidden_hits")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|r| r.get("role_name").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            let escalations = item
                .get("scope_escalations")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|r| {
                            let rn = r.get("role_name").and_then(Value::as_str)?;
                            let lv = r.get("actual_scope_level").and_then(Value::as_str).unwrap_or("");
                            let sev = r.get("severity").and_then(Value::as_str).unwrap_or("");
                            Some(format!("{rn}@{lv} [{sev}]"))
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            let unexpected = item
                .get("unexpected_roles")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|r| {
                            let rn = r.get("role_name").and_then(Value::as_str)?;
                            let sev = r.get("severity").and_then(Value::as_str).unwrap_or("");
                            Some(format!("{rn} [{sev}]"))
                        })
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();

            lines.push(
                [
                    csv_escape_safe(s("id")),
                    csv_escape_safe(s("display_name_ko")),
                    csv_escape_safe(s("display_name_en")),
                    csv_escape_safe(s("name_pattern")),
                    csv_escape_safe(s("category")),
                    csv_escape_safe(s("identity_kind")),
                    csv_escape_safe(if write_flag { "true" } else { "false" }),
                    csv_escape_safe(s("enable_flag")),
                    csv_escape_safe(s("terraform_module")),
                    csv_escape_safe(s("verification_status")),
                    csv_escape_safe(&obs_pids),
                    csv_escape_safe(&exp_roles),
                    csv_escape_safe(&obs_roles),
                    csv_escape_safe(&missing),
                    csv_escape_safe(&forbidden),
                    csv_escape_safe(&escalations),
                    csv_escape_safe(&unexpected),
                    csv_escape_safe(""),
                    csv_escape_safe(verdict),
                    csv_escape_safe(&score),
                    csv_escape_safe(digest),
                ]
                .join(","),
            );
        }
    }
    if let Some(unmatched) = payload.get("unmatched_fdai_identities").and_then(Value::as_array) {
        for u in unmatched {
            let name = u.get("name").and_then(Value::as_str).unwrap_or("");
            let pid = u.get("principal_id").and_then(Value::as_str).unwrap_or("");
            let risk = u.get("risk_level").and_then(Value::as_str).unwrap_or("info");
            let roles = u
                .get("observed_roles")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" | ")
                })
                .unwrap_or_default();
            lines.push(
                [
                    csv_escape_safe(&format!("unmatched:{name}")),
                    csv_escape_safe("매니페스트 외 FDAI 관리 ID"),
                    csv_escape_safe("Unmatched FDAI Managed Identity"),
                    csv_escape_safe(name),
                    csv_escape_safe("unmatched_drift"),
                    csv_escape_safe("user_assigned_mi"),
                    csv_escape_safe("false"),
                    csv_escape_safe("untracked"),
                    csv_escape_safe("untracked"),
                    csv_escape_safe("unmatched_drift"),
                    csv_escape_safe(pid),
                    csv_escape_safe(""),
                    csv_escape_safe(&roles),
                    csv_escape_safe(""),
                    csv_escape_safe(""),
                    csv_escape_safe(""),
                    csv_escape_safe(""),
                    csv_escape_safe(risk),
                    csv_escape_safe(verdict),
                    csv_escape_safe(&score),
                    csv_escape_safe(digest),
                ]
                .join(","),
            );
        }
    }
    format!("\u{FEFF}{}", lines.join("\n"))
}

pub(super) async fn api_settings_iam_identities_get(
    State(state): State<AppState>,
    Query(query): Query<DeploymentIdentitiesQuery>,
) -> Response {
    let manifest = match load_embedded_azure_identity_manifest() {
        Ok(m) => {
            if let Err(errs) = validate_azure_identity_manifest(&m) {
                return settings_json_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({
                        "measured": false,
                        "reason": format!("Azure identity manifest validation failed: {}", errs.join("; ")),
                    }),
                );
            }
            m
        }
        Err(err) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({
                    "measured": false,
                    "reason": err,
                }),
            );
        }
    };

    let mode = query.mode.as_deref().unwrap_or("live");
    let snapshot = if mode.eq_ignore_ascii_case("blueprint") {
        LiveRbacSnapshot {
            db_measured: false,
            db_reason: Some("Blueprint pre-deploy specification mode selected.".to_string()),
            ..Default::default()
        }
    } else {
        fetch_live_rbac_snapshot(&state).await
    };

    let payload = build_deployment_identities_payload_filtered(
        &manifest,
        &snapshot,
        mode,
        query.category.as_deref(),
        query.subscription_id.as_deref(),
        query.status.as_deref(),
        query.q.as_deref(),
    );

    settings_json_response(
        StatusCode::OK,
        json!({
            "measured": true,
            "source": if snapshot.db_measured { "postgres_ontology_reconciled" } else { "embedded_manifest_blueprint" },
            "own": super::part8c_own_installation::own_installation(&snapshot),
            "deployment_identities": payload,
        }),
    )
}

pub(super) async fn api_settings_iam_identities_export(
    State(state): State<AppState>,
    Query(query): Query<DeploymentIdentitiesExportQuery>,
) -> Response {
    let manifest = match load_embedded_azure_identity_manifest() {
        Ok(m) => {
            if let Err(errs) = validate_azure_identity_manifest(&m) {
                return settings_json_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    json!({
                        "measured": false,
                        "reason": format!("Azure identity manifest validation failed: {}", errs.join("; ")),
                    }),
                );
            }
            m
        }
        Err(err) => {
            return settings_json_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                json!({ "measured": false, "reason": err }),
            );
        }
    };
    let mode = query.mode.as_deref().unwrap_or("live");
    let snapshot = if mode.eq_ignore_ascii_case("blueprint") {
        LiveRbacSnapshot {
            db_measured: false,
            db_reason: Some("Blueprint pre-deploy specification mode selected.".to_string()),
            ..Default::default()
        }
    } else {
        fetch_live_rbac_snapshot(&state).await
    };
    let payload = build_deployment_identities_payload_filtered(
        &manifest,
        &snapshot,
        mode,
        query.category.as_deref(),
        query.subscription_id.as_deref(),
        query.status.as_deref(),
        query.q.as_deref(),
    );

    let fmt = query
        .format
        .as_deref()
        .unwrap_or("json")
        .trim()
        .to_ascii_lowercase();
    if fmt == "csv" {
        let csv = render_identities_csv(&payload);
        return (
            StatusCode::OK,
            [
                (
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/csv; charset=utf-8"),
                ),
                (
                    header::CONTENT_DISPOSITION,
                    HeaderValue::from_static(
                        "attachment; filename=\"fdai-deployment-identities.csv\"",
                    ),
                ),
                (
                    header::CACHE_CONTROL,
                    HeaderValue::from_static("no-store"),
                ),
            ],
            csv,
        )
            .into_response();
    }

    let body = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    (
        StatusCode::OK,
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json; charset=utf-8"),
            ),
            (
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static(
                    "attachment; filename=\"fdai-deployment-identities.json\"",
                ),
            ),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-store"),
            ),
        ],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod deployment_identities_tests {
    use super::*;

    #[test]
    fn deployment_identities_reconciles_verified_missing_and_overprivileged() {
        let manifest = load_embedded_azure_identity_manifest().expect("manifest");
        let snapshot = LiveRbacSnapshot {
            secrets: None,
            db_measured: true,
            db_reason: None,
            identities: vec![
                ObservedManagedIdentity {
                    resource_id: "/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-prod-inventory".to_string(),
                    name: "id-fdai-prod-inventory".to_string(),
                    subscription_id: "sub-1".to_string(),
                    resource_group: "rg-fdai".to_string(),
                    principal_id: "pid-inv".to_string(),
                    client_id: "cid-inv".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
                ObservedManagedIdentity {
                    resource_id: "/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-prod-executor-shadow".to_string(),
                    name: "id-fdai-prod-executor-shadow".to_string(),
                    subscription_id: "sub-1".to_string(),
                    resource_group: "rg-fdai".to_string(),
                    principal_id: "pid-iso".to_string(),
                    client_id: "cid-iso".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
                ObservedManagedIdentity {
                    resource_id: "/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-prod-operator-api".to_string(),
                    name: "id-fdai-prod-operator-api".to_string(),
                    subscription_id: "sub-1".to_string(),
                    resource_group: "rg-fdai".to_string(),
                    principal_id: "pid-op".to_string(),
                    client_id: "cid-op".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
            ],
            role_assignments: vec![
                // inventory has all required non-optional roles (Reader, AcrPull, KV Secrets User)
                ObservedRoleAssignment {
                    principal_id: "pid-inv".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "acdd72a7-3385-48ef-bd42-f606fba81ae7".to_string(),
                    role_name: "Reader".to_string(),
                    scope: "/subscriptions/sub-1".to_string(),
                    ..Default::default()
                },
                ObservedRoleAssignment {
                    principal_id: "pid-inv".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "7f951dda-4ed3-4680-a7ca-43fe172d538d".to_string(),
                    role_name: "AcrPull".to_string(),
                    scope: "/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.ContainerRegistry/registries/acrfdai".to_string(),
                    ..Default::default()
                },
                ObservedRoleAssignment {
                    principal_id: "pid-inv".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "4633458b-17de-408a-b874-0445c86b69e6".to_string(),
                    role_name: "Key Vault Secrets User".to_string(),
                    scope: "/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.KeyVault/vaults/kvfdai/secrets/state-store-dsn".to_string(),
                    ..Default::default()
                },
                // isolated-executor only has AcrPull -> missing_roles
                ObservedRoleAssignment {
                    principal_id: "pid-iso".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "7f951dda-4ed3-4680-a7ca-43fe172d538d".to_string(),
                    role_name: "AcrPull".to_string(),
                    scope: "/subscriptions/sub-1/resourceGroups/rg-fdai/providers/Microsoft.ContainerRegistry/registries/acrfdai".to_string(),
                    ..Default::default()
                },
                // operator-api accidentally has Owner -> over_privileged
                ObservedRoleAssignment {
                    principal_id: "pid-op".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "8e3af657-a8ff-443c-a75c-2fe8c4bcb635".to_string(),
                    role_name: "Owner".to_string(),
                    scope: "/subscriptions/sub-1".to_string(),
                    ..Default::default()
                },
            ],
            total_subscription_role_assignments: 5,
            per_subscription_role_counts: BTreeMap::from([("sub-1".to_string(), 5)]),
            role_assignments_truncated: false,
            distinct_subscriptions: vec!["sub-1".to_string()],
            last_synced_at_utc: Some("2026-12-17T00:00:00Z".to_string()),
            snapshot_age_seconds: Some(90),
        };

        let payload = build_deployment_identities_payload(&manifest, &snapshot, "live", None, None);
        let items = payload["identities"].as_array().expect("identities array");
        let status_of = |id: &str| -> String {
            items
                .iter()
                .find(|x| x["id"] == id)
                .and_then(|x| x["verification_status"].as_str())
                .unwrap_or("")
                .to_string()
        };

        assert_eq!(status_of("console-static-web-app"), "no_identity_required");
        assert_eq!(status_of("inventory-observer"), "verified");
        assert_eq!(status_of("isolated-executor"), "missing_roles");
        assert_eq!(status_of("core-executor"), "not_deployed");
        assert_eq!(status_of("operator-api"), "over_privileged");
        assert_eq!(payload["summary"]["verified_count"], 1);
        assert_eq!(payload["summary"]["missing_roles_count"], 1);
        assert_eq!(payload["summary"]["over_privileged_count"], 1);
    }

    #[test]
    fn deployment_identities_unmeasured_and_csv_formula_guard() {
        let manifest = load_embedded_azure_identity_manifest().expect("manifest");
        let snapshot = LiveRbacSnapshot {
            db_measured: false,
            db_reason: Some("no db".to_string()),
            ..Default::default()
        };
        let payload = build_deployment_identities_payload(&manifest, &snapshot, "live", None, None);
        assert_eq!(payload["db_measured"], false);
        assert!(payload["summary"]["total_subscription_role_assignments"].is_null());
        assert_eq!(csv_escape_safe("=CMD|'/C calc'!A0"), "\"'=CMD|'/C calc'!A0\"");
        let csv = render_identities_csv(&payload);
        assert!(csv.contains("console-static-web-app"));
        assert!(csv.contains("inventory-observer"));
    }

    #[tokio::test]
    async fn deployment_identities_http_endpoints_return_blueprint_and_exports() {
        use axum::body::Body;
        use http_body_util::BodyExt;
        use std::path::PathBuf;
        use tower::ServiceExt;

        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let state = crate::AppState::from_repo_root(root, "http://127.0.0.1:59996".to_string());
        let app = crate::build_router(state);

        let resp = app
            .clone()
            .oneshot(
                axum::http::Request::builder()
                    .uri("/api/v1/settings/iam/identities?mode=blueprint")
                    .body(Body::empty())
                    .expect("req"),
            )
            .await
            .expect("resp");
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.expect("body").to_bytes();
        let v: Value = serde_json::from_slice(&bytes).expect("json");
        assert_eq!(v["measured"], true);
        assert_eq!(v["deployment_identities"]["mode"], "blueprint");
        assert_eq!(
            v["deployment_identities"]["direct_infra_mutation_blocked"],
            true
        );

        let csv_resp = app.clone().clone()
            .oneshot(
                axum::http::Request::builder()
                    .uri("/api/v1/settings/iam/identities/export?format=csv")
                    .body(Body::empty())
                    .expect("csv req"),
            )
            .await
            .expect("csv resp");
        assert_eq!(csv_resp.status(), StatusCode::OK);
        assert_eq!(
            csv_resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|h| h.to_str().ok()),
            Some("text/csv; charset=utf-8")
        );
        let csv_bytes = csv_resp
            .into_body()
            .collect()
            .await
            .expect("csv body")
            .to_bytes();
        let csv_text = String::from_utf8_lossy(&csv_bytes);
        assert!(csv_text.starts_with('\u{FEFF}'));
        assert!(csv_text.contains("console-static-web-app"));
        assert!(csv_text.contains("deploy-runner"));

        let bp_json_resp = app
            .oneshot(
                axum::http::Request::builder()
                    .uri("/api/v1/settings/iam/identities/export?format=json&mode=blueprint")
                    .body(Body::empty())
                    .expect("bp json req"),
            )
            .await
            .expect("bp json resp");
        assert_eq!(bp_json_resp.status(), StatusCode::OK);
        let bp_bytes = bp_json_resp
            .into_body()
            .collect()
            .await
            .expect("bp body")
            .to_bytes();
        let bp_v: Value = serde_json::from_slice(&bp_bytes).expect("bp json");
        assert_eq!(bp_v["mode"], "blueprint");
        assert_eq!(bp_v["db_measured"], false);
    }

    #[test]
    fn deployment_identities_disambiguates_devgw_strict_roles_and_multi_sub_limit() {
        let manifest = load_embedded_azure_identity_manifest().expect("manifest");
        // Strict role check: Storage "Reader and Data Access" must NOT satisfy ARM "Reader"
        assert!(!role_satisfies_expected("Reader and Data Access", "Reader"));
        assert!(role_satisfies_expected("FDAI Reader v1 prod", "Reader"));
        for role in ["FDAI DB Restore Drill Operator", "FDAI VM Task Runner"] {
            assert!(role_satisfies_expected(&format!("{role} 1a2b3c4d"), role));
            assert!(!role_satisfies_expected(&format!("{role} 1a2b3c4d"), "Reader"));
        }

        // Suffix-first disambiguates devgw-executor even with shared component tag
        // and multi-suffix matches ingestion-worker & scheduler without tags
        let snapshot = LiveRbacSnapshot {
            secrets: None,
            db_measured: true,
            db_reason: None,
            identities: vec![
                ObservedManagedIdentity {
                    resource_id: "/subscriptions/sub-a/resourceGroups/rg-1/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-devgw-executor".to_string(),
                    name: "id-fdai-devgw-executor".to_string(),
                    subscription_id: "sub-a".to_string(),
                    resource_group: "rg-1".to_string(),
                    principal_id: "pid-devgw-exec".to_string(),
                    client_id: "cid-1".to_string(),
                    component_tag: "dev-operations-gateway".to_string(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
                ObservedManagedIdentity {
                    resource_id: "/subscriptions/sub-b/resourceGroups/rg-2/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-ingestion-worker".to_string(),
                    name: "id-fdai-ingestion-worker".to_string(),
                    subscription_id: "sub-b".to_string(),
                    resource_group: "rg-2".to_string(),
                    principal_id: "pid-ing-w".to_string(),
                    client_id: "cid-2".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
                ObservedManagedIdentity {
                    resource_id: "/subscriptions/sub-b/resourceGroups/rg-2/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-scheduler".to_string(),
                    name: "id-fdai-scheduler".to_string(),
                    subscription_id: "sub-b".to_string(),
                    resource_group: "rg-2".to_string(),
                    principal_id: "pid-sched".to_string(),
                    client_id: "cid-3".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
                ObservedManagedIdentity {
                    resource_id: "/subscriptions/sub-a/resourceGroups/rg-1/providers/Microsoft.ManagedIdentity/userAssignedIdentities/id-fdai-untracked-custom".to_string(),
                    name: "id-fdai-untracked-custom".to_string(),
                    subscription_id: "sub-a".to_string(),
                    resource_group: "rg-1".to_string(),
                    principal_id: "pid-drift".to_string(),
                    client_id: "cid-4".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
            ],
            role_assignments: vec![],
            total_subscription_role_assignments: 5000,
            per_subscription_role_counts: BTreeMap::from([
                ("sub-a".to_string(), 2500),
                ("sub-b".to_string(), 2500),
            ]),
            role_assignments_truncated: false,
            distinct_subscriptions: vec!["sub-a".to_string(), "sub-b".to_string()],
            last_synced_at_utc: Some("2026-12-17T00:00:00Z".to_string()),
            snapshot_age_seconds: Some(300),
        };

        // Category filter must preserve global KPI counts while filtering rows
        let payload = build_deployment_identities_payload(
            &manifest,
            &snapshot,
            "live",
            Some("resource_mutation_thor"),
            None,
        );
        assert_eq!(payload["summary"]["observed_fdai_mi_count"], 3);
        assert_eq!(payload["summary"]["max_subscription_role_assignments"], 2500);
        assert_eq!(payload["summary"]["role_assignment_utilization_pct"], 62.5);
        let items = payload["identities"].as_array().expect("items");
        let exec = items
            .iter()
            .find(|x| x["id"] == "devgw-executor")
            .expect("devgw-executor must match");
        assert_eq!(exec["observed_count"], 1);
        let csv = render_identities_csv(&payload);
        assert!(csv.contains("unmatched:id-fdai-untracked-custom"));
        assert!(csv.contains("unmatched_drift"));
    }

    #[test]
    fn deployment_identities_backfills_sub_detects_scope_escalation_unexpected_and_readiness() {
        let manifest = load_embedded_azure_identity_manifest().expect("manifest");
        let snapshot = LiveRbacSnapshot {
            secrets: None,
            db_measured: true,
            db_reason: None,
            identities: vec![
                ObservedManagedIdentity {
                    resource_id: "scope-abc123/resource-group/rg-fdai-aca/providers/microsoft.managedidentity/userassignedidentities/id-fdai-console-koreacentral".to_string(),
                    name: "id-fdai-console-koreacentral".to_string(),
                    subscription_id: String::new(),
                    resource_group: "rg-fdai-aca".to_string(),
                    principal_id: "pid-console".to_string(),
                    client_id: "cid-console".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
                ObservedManagedIdentity {
                    resource_id: "scope-abc123/resource-group/rg-fdai-aca/providers/microsoft.managedidentity/userassignedidentities/id-fdai-stranger".to_string(),
                    name: "id-fdai-stranger".to_string(),
                    subscription_id: String::new(),
                    resource_group: "rg-fdai-aca".to_string(),
                    principal_id: "pid-rogue".to_string(),
                    client_id: "cid-rogue".to_string(),
                    component_tag: String::new(),
                    vertical_tag: String::new(),
                    ..Default::default()
                },
            ],
            role_assignments: vec![
                ObservedRoleAssignment {
                    principal_id: "pid-console".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "acdd72a7-3385-48ef-bd42-f606fba81ae7".to_string(),
                    role_name: "Reader".to_string(),
                    scope: "/subscriptions/00000000-0000-0000-0000-00000000a060".to_string(),
                    ..Default::default()
                },
                ObservedRoleAssignment {
                    principal_id: "pid-console".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "73c42c96-874c-492b-b04d-ab87d138a893".to_string(),
                    role_name: "Log Analytics Reader".to_string(),
                    scope: "/subscriptions/00000000-0000-0000-0000-00000000a060".to_string(),
                    ..Default::default()
                },
                ObservedRoleAssignment {
                    principal_id: "pid-rogue".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "b24988ac-6180-42a0-ab88-20f7382dd24c".to_string(),
                    role_name: "Contributor".to_string(),
                    scope: "/subscriptions/00000000-0000-0000-0000-00000000a060".to_string(),
                    ..Default::default()
                },
            ],
            total_subscription_role_assignments: 65,
            per_subscription_role_counts: BTreeMap::from([(
                "00000000-0000-0000-0000-00000000a060".to_string(),
                65,
            )]),
            role_assignments_truncated: false,
            distinct_subscriptions: vec!["00000000-0000-0000-0000-00000000a060".to_string()],
            last_synced_at_utc: Some("2026-12-17T01:00:00Z".to_string()),
            snapshot_age_seconds: Some(120),
        };

        let payload = build_deployment_identities_payload_filtered(
            &manifest,
            &snapshot,
            "live",
            None,
            None,
            Some("missing_roles"),
            Some("console"),
        );
        assert_eq!(payload["readiness_verdict"], "BLOCK");
        assert_eq!(payload["summary"]["scope_escalated_count"], 0);
        assert_eq!(payload["summary"]["unexpected_roles_count"], 1);
        assert_eq!(payload["summary"]["unmatched_high_priv_count"], 1);
        assert_eq!(payload["evidence_freshness"]["freshness_status"], "fresh");
        let items = payload["identities"].as_array().expect("filtered items");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "installed-console");
        assert_eq!(
            items[0]["observed_instances"][0]["subscription_id"],
            "00000000-0000-0000-0000-00000000a060"
        );
        assert_eq!(items[0]["unexpected_roles"][0]["role_name"], "Reader", "the installer never gives the Console Reader");
        assert_eq!(
            payload["unmatched_fdai_identities"][0]["risk_level"],
            "critical"
        );
        assert_eq!(
            payload["per_subscription_matrix"].as_array().expect("matrix").len(),
            1
        );
        let csv = render_identities_csv(&payload);
        assert!(csv.contains("scope_escalations,unexpected_roles,risk_level,readiness_verdict"));
        assert!(csv.contains("BLOCK"));
        assert!(csv.contains("critical"));
    }

    fn identity(place: &str, name: &str, group: &str) -> ObservedManagedIdentity {
        ObservedManagedIdentity {
            resource_id: format!("{place}/providers/microsoft.managedidentity/userassignedidentities/{name}"),
            name: name.to_string(),
            resource_group: place.rsplit('/').next().unwrap_or_default().to_string(),
            principal_id: format!("pid-{name}"),
            reader_group: group.to_string(),
            ..Default::default()
        }
    }

    fn assignment(principal: &str, role: &str, scope: &str) -> ObservedRoleAssignment {
        ObservedRoleAssignment {
            principal_id: principal.to_string(),
            role_name: role.to_string(),
            scope: scope.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn each_installation_is_judged_alone_and_the_reader_group_counts() {
        let manifest = load_embedded_azure_identity_manifest().expect("manifest");
        let (one, two) = ("scope-a/resource-group/rg-one", "scope-b/resource-group/rg-two");
        let subscription = "/subscriptions/00000000-0000-0000-0000-000000000001";
        let secret = format!("{subscription}/resourceGroups/rg-one/providers/Microsoft.KeyVault/vaults/kv/secrets/s");
        let registry = format!("{subscription}/resourceGroups/rg-one/providers/Microsoft.ContainerRegistry/registries/acr");
        let mut role_assignments = Vec::new();
        for console in ["pid-id-fdai-console-krc", "pid-demo-fdai-id-console-prd"] {
            role_assignments.push(assignment(console, "AcrPull", &registry));
            role_assignments.push(assignment(console, "Key Vault Secrets User", &secret));
            role_assignments.push(assignment(console, "Log Analytics Reader", subscription));
        }
        role_assignments.push(assignment("pid-id-fdai-console-krc", "Reader", subscription));
        role_assignments.push(assignment("pid-demo-fdai-id-agent-prd", "AcrPull", &registry));
        role_assignments.push(assignment("pid-demo-fdai-id-agent-prd", "Contributor", &format!("{subscription}/resourceGroups/rg-two")));
        role_assignments.push(assignment("the-group", "Reader", "/providers/Microsoft.Management/managementGroups/root"));
        role_assignments.push(assignment("pid-id-fdairhx-release", "AcrPull", &registry));
        let snapshot = LiveRbacSnapshot {
            db_measured: true,
            identities: vec![
                identity(one, "id-fdai-console-krc", ""),
                identity(two, "demo-fdai-id-console-prd", ""),
                identity(two, "demo-fdai-id-agent-prd", ""),
                identity(one, "id-fdai-arg-reader-00", "the-group"),
                identity(one, "id-fdai-arg-reader-01", "the-group"),
                identity(two, "id-fdai-arg-reader-00", ""),
                identity(one, "id-fdairhx-release", ""),
            ],
            role_assignments,
            ..Default::default()
        };
        let payload = build_deployment_identities_payload(&manifest, &snapshot, "live", None, None);
        let rows = payload["identities"].as_array().expect("rows");
        let row = |id: &str| rows.iter().find(|r| r["id"] == id).unwrap_or_else(|| panic!("{id}"));
        assert_eq!(row(&format!("installed-console@{one}"))["verification_status"], "unexpected_roles");
        assert_eq!(row(&format!("installed-console@{two}"))["verification_status"], "verified");
        assert_eq!(row("installed-agent")["unexpected_roles"][0]["role_name"], "Contributor");
        let pool = row(&format!("arg-uami-pool@{one}"));
        assert_eq!(pool["verification_status"], "verified", "a management group is a planned scope");
        assert_eq!(pool["observed_instances"][1]["roles"][0]["via_group"], true);
        assert_eq!(row(&format!("arg-uami-pool@{two}"))["verification_status"], "missing_roles");
        assert_eq!(row("release-hub")["observed_count"], 1);
        assert_eq!(payload["unmatched_fdai_identities"].as_array().map(Vec::len), Some(0));
    }
}
