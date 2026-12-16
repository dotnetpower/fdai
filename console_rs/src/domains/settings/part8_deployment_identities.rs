//! Deployment Identity Manifest & Live Azure RBAC Reconciliation API.
//! Exposes `/api/v4/settings/iam/identities` and `/api/v4/settings/iam/identities/export`.
//! Strictly read-only: never mutates Azure RBAC or infrastructure directly.

#[allow(unused_imports)]
use super::*;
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
}

#[derive(Debug, Clone, Default)]
pub(super) struct ObservedRoleAssignment {
    pub principal_id: String,
    pub principal_type: String,
    pub role_definition_id: String,
    pub role_name: String,
    pub scope: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct LiveRbacSnapshot {
    pub db_measured: bool,
    pub db_reason: Option<String>,
    pub identities: Vec<ObservedManagedIdentity>,
    pub role_assignments: Vec<ObservedRoleAssignment>,
    pub total_subscription_role_assignments: usize,
    pub per_subscription_role_counts: BTreeMap<String, usize>,
    pub role_assignments_truncated: bool,
    pub distinct_subscriptions: Vec<String>,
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
            "PostgreSQL Flexible Management Service Contributor".to_string()
        }
        other if !other.is_empty() => format!("Custom/Role ({other})"),
        _ => "Unknown Role".to_string(),
    }
}

fn extract_subscription_from_arm_id(id: &str) -> String {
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
            let matched = if suf.ends_with('-') {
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

    // 3. Regional ACA deployment naming patterns (e.g. id-fdai-console-<region>, id-fdai-core-observer-<region>)
    if name_lc.contains("core-observer") || name_lc.contains("-observer-") {
        return Some("inventory-observer");
    }
    if name_lc.contains("-console-") || name_lc.ends_with("-console") {
        return Some("operator-api");
    }
    None
}

fn role_satisfies_expected(actual_role: &str, expected_role: &str) -> bool {
    let act = actual_role.trim().to_ascii_lowercase();
    let exp = expected_role.trim().to_ascii_lowercase();
    if act == exp {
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
    if act.starts_with("fdai vm forensic snapshot reader")
        && exp == "fdai vm forensic snapshot reader"
    {
        return true;
    }
    if act.starts_with("fdai vm task runner") && exp == "fdai vm task runner" {
        return true;
    }
    false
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
                 NULLIF(trim(properties->'tags'->>'fdai_component'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'tags'->>'fdai:vertical'), ''), '') \
        FROM ontology_resource \
        WHERE properties->>'type' = 'managed-identity' \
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
                 NULLIF(trim(properties->'properties'->>'roleDefinitionName'), ''), ''), \
        COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'scope'), ''), \
                 NULLIF(trim(properties->'properties'->>'scope'), ''), '') \
        FROM ontology_resource \
        WHERE properties->>'type' = 'authorization.role-assignment' \
          AND lower(COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'principalId'), ''), \
                             NULLIF(trim(properties->'properties'->>'principalId'), ''), '')) IN ( \
              SELECT lower(COALESCE(NULLIF(trim(properties->'properties'->'properties'->>'principalId'), ''), \
                                    NULLIF(trim(properties->'properties'->>'principalId'), ''), '')) \
              FROM ontology_resource \
              WHERE properties->>'type' = 'managed-identity' \
          ) \
        LIMIT 10000";

    let sub_count_sql = "SELECT \
        lower(COALESCE(NULLIF(substring(COALESCE(properties->'properties'->'properties'->>'scope', properties->'properties'->>'scope', '') from '(?i)/subscriptions/([^/]+)'), ''), '')), \
        count(*)::text \
        FROM ontology_resource \
        WHERE properties->>'type' = 'authorization.role-assignment' \
        GROUP BY 1";

    let (mi_res, ra_res, cnt_res) = tokio::join!(
        state.db.query_single_readonly(mi_sql),
        state.db.query_single_readonly(ra_sql),
        state.db.query_single_readonly(sub_count_sql),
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
        });
    }

    let mut role_assignments = Vec::with_capacity(ra_tbl.rows.len());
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
        let role_name = resolve_azure_role_name(&rdef, &rname_raw);
        role_assignments.push(ObservedRoleAssignment {
            principal_id: pid,
            principal_type: ptype,
            role_definition_id: rdef,
            role_name,
            scope,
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
    let truncated = role_assignments.len() >= 10_000;

    LiveRbacSnapshot {
        db_measured: true,
        db_reason: None,
        identities,
        role_assignments,
        total_subscription_role_assignments: total_ra,
        per_subscription_role_counts: per_sub_counts,
        role_assignments_truncated: truncated,
        distinct_subscriptions: subs.into_iter().collect(),
    }
}

pub(super) fn build_deployment_identities_payload(
    manifest: &AzureIdentityManifest,
    snapshot: &LiveRbacSnapshot,
    mode: &str,
    category_filter: Option<&str>,
    subscription_filter: Option<&str>,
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

    // Index role assignments by principal_id (lowercase)
    let mut ra_by_principal: BTreeMap<String, Vec<&ObservedRoleAssignment>> = BTreeMap::new();
    for ra in &snapshot.role_assignments {
        if let Some(ref sf) = sub_filter_lc {
            let ra_sub = extract_subscription_from_arm_id(&ra.scope).to_ascii_lowercase();
            if !ra_sub.is_empty() && ra_sub != *sf {
                continue;
            }
        }
        if !ra.principal_id.is_empty() {
            ra_by_principal
                .entry(ra.principal_id.to_ascii_lowercase())
                .or_default()
                .push(ra);
        }
    }

    // Map observed MIs to manifest entries
    let mut matched_by_entry: BTreeMap<&str, Vec<&ObservedManagedIdentity>> = BTreeMap::new();
    let mut unmatched_fdai: Vec<Value> = Vec::new();
    for mi in &snapshot.identities {
        if let Some(ref sf) = sub_filter_lc {
            if !mi.subscription_id.is_empty() && mi.subscription_id.to_ascii_lowercase() != *sf {
                continue;
            }
        }
        if let Some(entry_id) = match_identity_to_manifest(mi, &manifest.identities) {
            matched_by_entry.entry(entry_id).or_default().push(mi);
        } else {
            let name_lc = mi.name.to_ascii_lowercase();
            if name_lc.contains("fdai") || !mi.component_tag.is_empty() {
                let roles: Vec<String> = ra_by_principal
                    .get(&mi.principal_id.to_ascii_lowercase())
                    .map(|list| {
                        list.iter()
                            .map(|r| r.role_name.clone())
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect()
                    })
                    .unwrap_or_default();
                unmatched_fdai.push(json!({
                    "name": mi.name,
                    "resource_id": mi.resource_id,
                    "subscription_id": mi.subscription_id,
                    "resource_group": mi.resource_group,
                    "principal_id": mi.principal_id,
                    "client_id": mi.client_id,
                    "observed_roles": roles,
                }));
            }
        }
    }

    let mut verified_count = 0usize;
    let mut missing_roles_count = 0usize;
    let mut over_privileged_count = 0usize;
    let mut not_deployed_count = 0usize;
    let mut not_measured_count = 0usize;
    let mut no_identity_count = 0usize;
    let mut observed_fdai_mi_count = 0usize;
    let mut rows: Vec<Value> = Vec::new();

    for entry in &manifest.identities {
        let matched = matched_by_entry
            .get(entry.id.as_str())
            .cloned()
            .unwrap_or_default();
        observed_fdai_mi_count += matched.len();

        let mut actual_assignments: Vec<Value> = Vec::new();
        let mut actual_role_names: BTreeSet<String> = BTreeSet::new();
        let mut forbidden_hits: Vec<Value> = Vec::new();
        let mut observed_instances: Vec<Value> = Vec::new();

        for mi in &matched {
            let pid_lc = mi.principal_id.to_ascii_lowercase();
            let mi_ras = ra_by_principal.get(&pid_lc).cloned().unwrap_or_default();
            let mut mi_roles_vec = Vec::new();
            for ra in mi_ras {
                actual_role_names.insert(ra.role_name.clone());
                let is_forbidden = is_forbidden_role_hit(entry, ra);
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
                "subscription_id": mi.subscription_id,
                "resource_group": mi.resource_group,
                "principal_id": mi.principal_id,
                "client_id": mi.client_id,
                "roles": mi_roles_vec,
            }));
        }

        let mut missing_required_roles: Vec<String> = Vec::new();
        if !matched.is_empty() {
            for exp in &entry.expected_roles {
                if exp.optional_flag.is_some() {
                    continue;
                }
                let satisfied = actual_role_names
                    .iter()
                    .any(|act| role_satisfies_expected(act, &exp.role_name));
                if !satisfied {
                    missing_required_roles.push(exp.role_name.clone());
                }
            }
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
        } else if !missing_required_roles.is_empty() {
            missing_roles_count += 1;
            "missing_roles"
        } else {
            verified_count += 1;
            "verified"
        };

        if let Some(ref cf) = cat_filter_lc {
            let include = if cf == "alerts_only" {
                matches!(verification_status, "missing_roles" | "over_privileged")
            } else {
                entry.category.to_ascii_lowercase() == *cf
            };
            if !include {
                continue;
            }
        }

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

        rows.push(json!({
            "id": entry.id,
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
            "forbidden_hits": forbidden_hits,
            "verify_cli": verify_cli,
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

    json!({
        "manifest_id": manifest.manifest_id,
        "schema_version": manifest.schema_version,
        "manifest_digest": azure_identity_manifest_digest_hex(EMBEDDED_AZURE_IDENTITY_MANIFEST_JSON),
        "mode": effective_mode,
        "db_measured": snapshot.db_measured,
        "db_reason": snapshot.db_reason,
        "direct_infra_mutation_blocked": true,
        "categories": manifest.categories,
        "summary": {
            "total_manifest_identities": manifest.identities.len(),
            "filtered_identities": rows.len(),
            "observed_fdai_mi_count": observed_fdai_mi_count,
            "verified_count": verified_count,
            "missing_roles_count": missing_roles_count,
            "over_privileged_count": over_privileged_count,
            "not_deployed_count": not_deployed_count,
            "not_measured_count": not_measured_count,
            "no_identity_count": no_identity_count,
            "unmatched_fdai_count": unmatched_fdai.len(),
            "distinct_subscriptions": snapshot.distinct_subscriptions,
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
    let mut lines = vec![
        "id,display_name_ko,display_name_en,name_pattern,category,identity_kind,allows_target_write,enable_flag,terraform_module,verification_status,observed_principal_ids,expected_roles,observed_roles,missing_required_roles,forbidden_hits".to_string()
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
                ]
                .join(","),
            );
        }
    }
    if let Some(unmatched) = payload.get("unmatched_fdai_identities").and_then(Value::as_array) {
        for u in unmatched {
            let name = u.get("name").and_then(Value::as_str).unwrap_or("");
            let pid = u.get("principal_id").and_then(Value::as_str).unwrap_or("");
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

    let payload = build_deployment_identities_payload(
        &manifest,
        &snapshot,
        mode,
        query.category.as_deref(),
        query.subscription_id.as_deref(),
    );

    settings_json_response(
        StatusCode::OK,
        json!({
            "measured": true,
            "source": if snapshot.db_measured { "postgres_ontology_reconciled" } else { "embedded_manifest_blueprint" },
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
    let payload = build_deployment_identities_payload(
        &manifest,
        &snapshot,
        mode,
        query.category.as_deref(),
        query.subscription_id.as_deref(),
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
                },
                ObservedRoleAssignment {
                    principal_id: "pid-inv".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "7f951dda-4ed3-4680-a7ca-43fe172d538d".to_string(),
                    role_name: "AcrPull".to_string(),
                    scope: "/subscriptions/sub-1/resourceGroups/rg-fdai".to_string(),
                },
                ObservedRoleAssignment {
                    principal_id: "pid-inv".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "4633458b-17de-408a-b874-0445c86b69e6".to_string(),
                    role_name: "Key Vault Secrets User".to_string(),
                    scope: "/subscriptions/sub-1/resourceGroups/rg-fdai".to_string(),
                },
                // isolated-executor only has AcrPull -> missing_roles
                ObservedRoleAssignment {
                    principal_id: "pid-iso".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "7f951dda-4ed3-4680-a7ca-43fe172d538d".to_string(),
                    role_name: "AcrPull".to_string(),
                    scope: "/subscriptions/sub-1/resourceGroups/rg-fdai".to_string(),
                },
                // operator-api accidentally has Owner -> over_privileged
                ObservedRoleAssignment {
                    principal_id: "pid-op".to_string(),
                    principal_type: "ServicePrincipal".to_string(),
                    role_definition_id: "8e3af657-a8ff-443c-a75c-2fe8c4bcb635".to_string(),
                    role_name: "Owner".to_string(),
                    scope: "/subscriptions/sub-1".to_string(),
                },
            ],
            total_subscription_role_assignments: 5,
            per_subscription_role_counts: BTreeMap::from([("sub-1".to_string(), 5)]),
            role_assignments_truncated: false,
            distinct_subscriptions: vec!["sub-1".to_string()],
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
                    .uri("/api/v4/settings/iam/identities?mode=blueprint")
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
                    .uri("/api/v4/settings/iam/identities/export?format=csv")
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
                    .uri("/api/v4/settings/iam/identities/export?format=json&mode=blueprint")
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
        assert!(role_satisfies_expected(
            "FDAI VM Task Runner 1a2b3c4d",
            "FDAI VM Task Runner"
        ));

        // Suffix-first disambiguates devgw-executor even with shared component tag
        // and multi-suffix matches ingestion-worker & scheduler without tags
        let snapshot = LiveRbacSnapshot {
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
}
