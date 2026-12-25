//! SRP submodule `part2_existing_row_fingerprint` split from `azure_inventory_observer`.

#[allow(unused_imports)]
use super::*;
use super::outcome::{
    persist_campaign_state, push_unique, FailureKind, FailureSource, ObserverFailure,
    TerminalOutcome, STATE_STORE_ERROR_PREFIX,
};

/// What a cycle must report besides its rows.
#[derive(Default)]
pub(super) struct CycleNotes {
    reason_codes: Vec<String>,
    /// Constraints and query failures met during the cycle.
    failures: Vec<ObserverFailure>,
    /// The Resource Graph failure that made this an ARM listing cycle.
    fallback_from: Option<ObserverFailure>,
}


pub(super) fn existing_row_fingerprint(row_props: &Value) -> String {
    let name = row_props.get("name").and_then(Value::as_str).unwrap_or("");
    let ntype = row_props.get("type").and_then(Value::as_str).unwrap_or("");
    let location = row_props
        .get("location")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let inner = row_props.get("properties").unwrap_or(&Value::Null);
    let rg_lower = inner
        .get("resource_group")
        .or_else(|| inner.get("resourceGroup"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_lowercase();
    let state = inner
        .get("state")
        .or_else(|| inner.get("status"))
        .and_then(Value::as_str)
        .or_else(|| {
            inner
                .pointer("/properties/provisioningState")
                .and_then(Value::as_str)
        });
    let prov = inner
        .pointer("/properties/provisioningState")
        .and_then(Value::as_str);
    let tags = inner.get("tags").filter(|v| v.is_object());
    let props = inner.get("properties");
    let sku = inner.get("sku").filter(|v| !v.is_null());
    let kind = inner.get("kind").and_then(Value::as_str).unwrap_or("");
    let identity_type = inner.get("identity_type").and_then(Value::as_str);
    let precomputed_props_sha = inner.get("_raw_props_sha256").and_then(Value::as_str);
    compute_resource_fingerprint(
        name,
        ntype,
        &location,
        &rg_lower,
        state,
        tags,
        prov,
        props,
        sku,
        kind,
        identity_type,
        precomputed_props_sha,
    )
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CompletenessFlags {
    pub(super) resource_groups: bool,
    pub(super) subscriptions: bool,
    pub(super) resources: bool,
    pub(super) subnets: bool,
    pub(super) role_assignments: bool,
    /// When true (ARM fast lane), never overwrite existing non-RG rows whose detailed
    /// properties came from ARG; still insert new rows, update RGs, and tombstone deletions.
    pub(super) preserve_existing_resource_properties: bool,
    /// When true (ARG deep lane), skip tombstoning rows updated within the last 5 minutes
    /// so eventual ARG indexing lag never flickers rows just inserted by ARM fast lane.
    pub(super) skip_recent_tombstones: bool,
}

impl AzureInventoryObserverState {
    pub(super) async fn execute_arm_fast_cycle(
        &self,
        token: &str,
        seed: &TelemetrySeed,
        fallback_from: Option<ObserverFailure>,
    ) -> Result<SyncCycleReport, String> {
        let arm_base =
            validate_arm_base_url(&self.config.arm_base_url, self.config.allow_loopback_test)?;
        let saved_specs = self.load_saved_scope_specs().await;
        let rg_allow_map = super::rg_allowlist_map(&saved_specs);
        let subscriptions = self.resolve_subscriptions(&arm_base, token).await?;
        if subscriptions.is_empty() {
            return Err(String::from(
                "no enabled Azure subscriptions discovered for current identity",
            ));
        }

        let max_concurrency = fdai_contracts::runtime_settings::var("FDAI_ARM_FAST_CONCURRENCY")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(8)
            .clamp(1, 16);
        let semaphore = std::sync::Arc::new(tokio::sync::Semaphore::new(max_concurrency));
        let mut join_set = tokio::task::JoinSet::new();
        for sub_id in subscriptions.clone() {
            let permit_sem = std::sync::Arc::clone(&semaphore);
            let arm_base_owned = arm_base.clone();
            let token_owned = token.to_string();
            let allow_loopback = self.config.allow_loopback_test;
            let rg_allow = rg_allow_map.get(&sub_id.to_ascii_lowercase()).cloned();
            join_set.spawn(async move {
                let _permit = permit_sem.acquire_owned().await.ok();
                if let Some(rgs) = rg_allow {
                    // C2: RG-scoped ARM listing (works even when subscription-level Reader is absent).
                    let mut rg_rows = Vec::new();
                    let mut res_rows = Vec::new();
                    let mut rgs_ok = true;
                    let mut res_ok = true;
                    let mut any_rg = false;
                    let mut last_err: Option<String> = None;
                    let mut scoped_failures = Vec::new();
                    for rg in rgs {
                        let rg_meta_url = format!(
                            "{arm_base_owned}/subscriptions/{sub_id}/resourcegroups/{rg}?api-version=2021-04-01"
                        );
                        match send_arm_json(Method::GET, &rg_meta_url, &token_owned, None).await {
                            Ok(val) => {
                                any_rg = true;
                                rg_rows.push(val);
                            }
                            Err(err) => {
                                rgs_ok = false;
                                push_unique(&mut scoped_failures, ObserverFailure::classify(&err));
                                last_err = Some(err);
                            }
                        }
                        let rg_res_url = format!(
                            "{arm_base_owned}/subscriptions/{sub_id}/resourceGroups/{rg}/resources?api-version=2021-04-01"
                        );
                        match list_arm_paginated(&rg_res_url, &token_owned, allow_loopback).await {
                            Ok(page) => {
                                any_rg = true;
                                res_ok &= page.complete;
                                for failure in page.constraints {
                                    push_unique(&mut scoped_failures, failure);
                                }
                                res_rows.extend(page.rows);
                            }
                            Err(err) => {
                                res_ok = false;
                                push_unique(&mut scoped_failures, ObserverFailure::classify(&err));
                                last_err = Some(err);
                            }
                        }
                    }
                    let rg_res = if any_rg || rgs_ok {
                        Ok(ArgQueryPageResult {
                            rows: rg_rows,
                            complete: rgs_ok,
                            constraints: Vec::new(),
                        })
                    } else {
                        Err(last_err.clone().unwrap_or_else(|| String::from("rg_arm_list_failed")))
                    };
                    let res_res = if any_rg || res_ok {
                        Ok(ArgQueryPageResult {
                            rows: res_rows,
                            complete: res_ok,
                            constraints: Vec::new(),
                        })
                    } else {
                        Err(last_err.unwrap_or_else(|| String::from("rg_resources_list_failed")))
                    };
                    return (sub_id, rg_res, res_res, scoped_failures);
                }
                let rg_url = format!(
                    "{arm_base_owned}/subscriptions/{sub_id}/resourcegroups?api-version=2021-04-01"
                );
                let res_url = format!(
                    "{arm_base_owned}/subscriptions/{sub_id}/resources?api-version=2021-04-01"
                );
                let (rg_res, res_res) = tokio::join!(
                    list_arm_paginated(&rg_url, &token_owned, allow_loopback),
                    list_arm_paginated(&res_url, &token_owned, allow_loopback),
                );
                (sub_id, rg_res, res_res, Vec::new())
            });
        }

        let mut all_rows: Vec<Value> = Vec::new();
        let mut rgs_complete = true;
        let mut res_complete = true;
        let mut any_sub_succeeded = false;
        let mut last_rg_err: Option<String> = None;
        let mut failed_subscriptions: Vec<String> = Vec::new();
        let mut notes = CycleNotes {
            fallback_from,
            ..CycleNotes::default()
        };
        while let Some(joined) = join_set.join_next().await {
            let Ok((sub_id, rg_res, res_res, scoped_failures)) = joined else {
                rgs_complete = false;
                res_complete = false;
                push_unique(
                    &mut notes.failures,
                    ObserverFailure::new(FailureSource::Observer, FailureKind::Unclassified),
                );
                continue;
            };
            for failure in scoped_failures {
                push_unique(&mut notes.failures, failure);
            }
            let mut sub_failed = false;
            match rg_res {
                Ok(r) => {
                    any_sub_succeeded = true;
                    rgs_complete &= r.complete;
                    for failure in r.constraints {
                        push_unique(&mut notes.failures, failure);
                    }
                    all_rows.extend(r.rows);
                }
                Err(err) => {
                    rgs_complete = false;
                    sub_failed = true;
                    push_unique(&mut notes.failures, ObserverFailure::classify(&err));
                    last_rg_err = Some(err);
                }
            }
            match res_res {
                Ok(r) => {
                    any_sub_succeeded = true;
                    res_complete &= r.complete;
                    for failure in r.constraints {
                        push_unique(&mut notes.failures, failure);
                    }
                    all_rows.extend(r.rows);
                }
                Err(err) => {
                    res_complete = false;
                    sub_failed = true;
                    push_unique(&mut notes.failures, ObserverFailure::classify(&err));
                }
            }
            if sub_failed {
                failed_subscriptions.push(scope_prefix_for_subscription(&sub_id));
            }
        }
        if !failed_subscriptions.is_empty() && any_sub_succeeded {
            eprintln!(
                "[azure-inventory-observer] arm-fast partial failure on {}/{} subscriptions: {:?}",
                failed_subscriptions.len(),
                subscriptions.len(),
                failed_subscriptions
            );
        }
        if !any_sub_succeeded {
            if let Some(err) = last_rg_err {
                return Err(err);
            }
        }

        let all_rows = super::filter_rows_by_scope_specs(all_rows, &saved_specs);
        if !failed_subscriptions.is_empty() {
            notes
                .reason_codes
                .push(String::from("arm_fast_partial_subscription_failure"));
        }
        persist_observed_rows(
            &self.config,
            SyncLane::ArmFast,
            &subscriptions,
            &all_rows,
            CompletenessFlags {
                resource_groups: rgs_complete,
                subscriptions: false,
                resources: res_complete,
                subnets: false,
                role_assignments: false,
                preserve_existing_resource_properties: true,
                skip_recent_tombstones: false,
            },
            seed,
            Some((&arm_base, token)),
            &notes,
        )
        .await
        .map_err(|err| format!("{STATE_STORE_ERROR_PREFIX}{err}"))
    }

    pub(super) async fn execute_arg_deep_cycle(
        &self,
        token: &str,
        seed: &TelemetrySeed,
    ) -> Result<SyncCycleReport, CycleError> {
        let arm_base =
            validate_arm_base_url(&self.config.arm_base_url, self.config.allow_loopback_test)
                .map_err(String::from)?;
        let saved_specs = self.load_saved_scope_specs().await;
        let subscriptions = self.resolve_subscriptions(&arm_base, token).await?;
        if subscriptions.is_empty() {
            return Err(String::from(
                "no enabled Azure subscriptions discovered for current identity",
            )
            .into());
        }

        let containers_kql = super::apply_rg_filter_to_containers_kql(RESOURCE_CONTAINERS_KQL, &saved_specs);
        let resources_kql = super::apply_rg_filter_to_arg_kql(RESOURCES_KQL, &saved_specs);
        let authz_kql = super::apply_rg_filter_to_arg_kql(AUTHORIZATION_RESOURCES_KQL, &saved_specs);

        let mut notes = CycleNotes::default();
        let containers = query_arg_paginated(&arm_base, token, &subscriptions, &containers_kql).await;
        let resources = query_arg_paginated(&arm_base, token, &subscriptions, &resources_kql).await;
        let (containers, resources) = match (containers, resources) {
            (Ok(c), Ok(r)) => (c, r),
            (containers, resources) => {
                let errors = [containers.err(), resources.err()];
                let fallback = errors
                    .iter()
                    .flatten()
                    .map(|err| ObserverFailure::classify(err))
                    .find(|failure| failure.permits_arm_fallback());
                let Some(cause) = fallback else {
                    return Err(errors.into_iter().flatten().next().unwrap_or_default().into());
                };
                // C2: Fall back to ARM fast cycle when Microsoft.ResourceGraph is unregistered or blocked.
                eprintln!(
                    "[azure-inventory-observer] ARG unavailable ({}); falling back to ARM listing",
                    cause.summary()
                );
                return self
                    .execute_arm_fast_cycle(token, seed, Some(cause))
                    .await
                    .map_err(|error| CycleError {
                        error,
                        fallback_from: Some(cause),
                    });
            }
        };
        let mut note_query_failure = |query: &str, err: &str| {
            let failure = ObserverFailure::classify(err);
            eprintln!(
                "[azure-inventory-observer] ARG {query} query failed: {}",
                failure.summary()
            );
            notes.reason_codes.push(format!("{query}_query_failed"));
            push_unique(&mut notes.failures, failure);
        };
        let role_assignments = match query_arg_paginated(
            &arm_base,
            token,
            &subscriptions,
            &authz_kql,
        )
        .await
        {
            Ok(res) => res,
            Err(err) => {
                note_query_failure("role_assignments", &err);
                ArgQueryPageResult {
                    rows: Vec::new(),
                    complete: false,
                    constraints: Vec::new(),
                }
            }
        };

        let recent_changes = match query_arg_paginated(
            &arm_base,
            token,
            &subscriptions,
            RESOURCE_CHANGES_DELTA_KQL,
        )
        .await
        {
            Ok(res) => Some(res),
            Err(err) => {
                note_query_failure("recent_changes", &err);
                None
            }
        };
        let defender_assessments = match query_arg_paginated(
            &arm_base,
            token,
            &subscriptions,
            crate::subscription_shield_collector::DEFENDER_ASSESSMENTS_KQL,
        )
        .await
        {
            Ok(res) => Some(res),
            Err(err) => {
                note_query_failure("defender_assessments", &err);
                None
            }
        };
        let policy_noncompliant = match query_arg_paginated(
            &arm_base,
            token,
            &subscriptions,
            crate::subscription_shield_collector::POLICY_NONCOMPLIANT_KQL,
        )
        .await
        {
            Ok(res) => Some(res),
            Err(err) => {
                note_query_failure("policy_noncompliant", &err);
                None
            }
        };
        for constraint in [&containers, &resources, &role_assignments]
            .into_iter()
            .flat_map(|page| page.constraints.iter().copied())
        {
            push_unique(&mut notes.failures, constraint);
        }
        let mut all_rows =
            Vec::with_capacity(containers.rows.len() + resources.rows.len() + role_assignments.rows.len());
        all_rows.extend(containers.rows);
        all_rows.extend(resources.rows);
        all_rows.extend(role_assignments.rows);
        let mut all_rows = super::filter_rows_by_scope_specs(all_rows, &saved_specs);
        super::setting_reads::add_observed_settings(
            &self.setting_reads,
            &arm_base,
            token,
            self.config.allow_loopback_test,
            &subscriptions,
            &mut all_rows,
        )
        .await;

        let mut report = persist_observed_rows(
            &self.config,
            SyncLane::ArgDeep,
            &subscriptions,
            &all_rows,
            CompletenessFlags {
                resource_groups: containers.complete,
                subscriptions: containers.complete,
                resources: resources.complete,
                subnets: resources.complete,
                role_assignments: role_assignments.complete,
                preserve_existing_resource_properties: false,
                skip_recent_tombstones: true,
            },
            seed,
            Some((&arm_base, token)),
            &notes,
        )
        .await
        .map_err(|err| format!("{STATE_STORE_ERROR_PREFIX}{err}"))?;
        seed.ensure_cycle_lock()
            .await
            .map_err(|err| format!("{STATE_STORE_ERROR_PREFIX}{err}"))?;
        if let Some(dsn) = self.config.database_url.as_deref() {
            if let Ok(pg_cfg) = PgConnectionConfig::from_dsn(dsn) {
                let now_iso = format_utc_rfc3339_now();
                if let Some(delta) = recent_changes {
                    let arg_changed = super::delta_changes::persist_arg_delta_changes(
                        &pg_cfg,
                        &delta.rows,
                        report.cycle_seq,
                        &now_iso,
                    )
                    .await;
                    for rid in arg_changed {
                        if report.changed_resource_ids.len() < 1_024
                            && !report.changed_resource_ids.contains(&rid)
                        {
                            report.changed_resource_ids.push(rid);
                        }
                    }
                }
                let (def_rows, def_complete) = defender_assessments
                    .map(|r| (r.rows, r.complete))
                    .unwrap_or_else(|| (Vec::new(), false));
                let (pol_rows, pol_complete) = policy_noncompliant
                    .map(|r| (r.rows, r.complete))
                    .unwrap_or_else(|| (Vec::new(), false));
                if !def_rows.is_empty() || !pol_rows.is_empty() || def_complete || pol_complete {
                    let _ = super::delta_changes::persist_cloud_security_posture_findings(
                        &pg_cfg,
                        &def_rows,
                        def_complete,
                        &pol_rows,
                        pol_complete,
                        &now_iso,
                    )
                    .await;
                }
            }
        }
        Ok(report)
    }
}

pub(super) async fn persist_observed_rows(
    config: &ObserverConfig,
    lane: SyncLane,
    subscriptions: &[String],
    rows: &[Value],
    flags: CompletenessFlags,
    seed: &TelemetrySeed,
    arm_access_ctx: Option<(&str, &str)>,
    notes: &CycleNotes,
) -> Result<SyncCycleReport, String> {
    let dsn = config
        .database_url
        .as_deref()
        .ok_or_else(|| String::from("FDAI_DATABASE_URL is not configured"))?;
    let pg_cfg = PgConnectionConfig::from_dsn(dsn)?;

    let mut projected_by_id: BTreeMap<String, ProjectedResource> = BTreeMap::new();
    let mut links_set: BTreeMap<(String, String, String), ProjectedLink> = BTreeMap::new();
    let mut rg_count = 0_usize;
    let mut role_count = 0_usize;

    for row in rows {
        let (recs, links) = project_arg_row(row);
        for rec in recs {
            if rec.neutral_type == "resource-group" {
                rg_count += 1;
            } else if rec.neutral_type == "authorization.role-assignment" {
                role_count += 1;
            }
            projected_by_id.insert(rec.neutral_id.clone(), rec);
        }
        for link in links {
            links_set.insert(
                (link.from_id.clone(), link.link_type.clone(), link.to_id.clone()),
                link,
            );
        }
    }

    let observed_scopes: BTreeSet<String> = subscriptions
        .iter()
        .map(|s| scope_prefix_for_subscription(s))
        .collect();

    let mut client = PgWireClient::connect(&pg_cfg).await?;

    let (ai_telemetry_deltas, ai_policy_state) =
        super::agent_enrichment::load_ai_agent_discovery_state(&mut client).await;
    let agent_discovery_batch =
        super::agent_enrichment::enrich_projected_inventory_with_ai_agents_with_state(
            &mut projected_by_id,
            &mut links_set,
            &ai_telemetry_deltas,
            &ai_policy_state,
            current_unix_ms(),
        );

    // Resolve existing catalog metadata dynamically so constraints stay 100% consistent.
    let res_meta = client
        .simple_query(
            "SELECT type_version, catalog_digest FROM ontology_resource \
             WHERE object_type = 'Resource' AND type_version IS NOT NULL AND catalog_digest IS NOT NULL \
             LIMIT 1",
        )
        .await?;
    let (res_type_ver, res_cat_digest) = res_meta
        .rows
        .first()
        .and_then(|r| Some((r.first()?.clone()?, r.get(1)?.clone()?)))
        .map_or((None, None), |(v, d)| (Some(v), Some(d)));

    let link_meta = client
        .simple_query(
            "SELECT type_version, catalog_digest FROM ontology_link \
             WHERE link_type = 'contains' AND type_version IS NOT NULL AND catalog_digest IS NOT NULL \
             LIMIT 1",
        )
        .await?;
    let (link_type_ver, link_cat_digest) = link_meta
        .rows
        .first()
        .and_then(|r| Some((r.first()?.clone()?, r.get(1)?.clone()?)))
        .map_or((None, None), |(v, d)| (Some(v), Some(d)));

    // Load existing Resource rows for observed subscription scopes.
    let mut existing: HashMap<String, ExistingRowMeta> = HashMap::new();
    for scope in &observed_scopes {
        let eq_lit = pg_quote_literal(scope);
        let like_lit = pg_quote_literal(&format!("{scope}/%"));
        let sql = format!(
            "SELECT id, properties::text, (updated_at > NOW() - INTERVAL '5 minutes') AS is_recent \
             FROM ontology_resource \
             WHERE object_type = 'Resource' AND (id = {eq_lit} OR id LIKE {like_lit})"
        );
        let res = client.simple_query(&sql).await?;
        for row in res.rows {
            if let (Some(Some(id)), Some(Some(props_raw))) = (row.first(), row.get(1)) {
                let is_recent = row
                    .get(2)
                    .and_then(|v| v.as_deref())
                    .is_some_and(|s| matches!(s.trim(), "t" | "true" | "TRUE" | "1"));
                if let Ok(props_val) = serde_json::from_str::<Value>(props_raw) {
                    let ntype = props_val
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    let fp = existing_row_fingerprint(&props_val);
                    existing.insert(
                        id.clone(),
                        ExistingRowMeta {
                            neutral_type: ntype,
                            fingerprint: fp,
                            updated_recently: is_recent,
                        },
                    );
                }
            }
        }
    }

    let mut to_insert: Vec<&ProjectedResource> = Vec::new();
    let mut to_update: Vec<&ProjectedResource> = Vec::new();
    for rec in projected_by_id.values() {
        match existing.get(&rec.neutral_id) {
            None => to_insert.push(rec),
            Some(prev) => {
                if flags.preserve_existing_resource_properties
                    && rec.neutral_type != "resource-group"
                {
                    continue;
                }
                if prev.fingerprint != rec.compare_fingerprint {
                    to_update.push(rec);
                }
            }
        }
    }

    // Strictly bounded tombstone detection: only delete rows whose authoritative lane succeeded completely.
    let mut to_delete: Vec<(String, String, String)> = Vec::new();
    for (existing_id, meta) in &existing {
        if projected_by_id.contains_key(existing_id) {
            continue;
        }
        if flags.skip_recent_tombstones && meta.updated_recently {
            continue;
        }
        let ntype = meta.neutral_type.as_str();
        let eligible = if ntype == "resource-group" {
            flags.resource_groups
        } else if ntype == "subscription" {
            flags.subscriptions
        } else if ntype == "authorization.role-assignment" {
            flags.role_assignments
        } else if ntype == "network.subnet" {
            flags.subnets
        } else if NON_TOP_LEVEL_RESOURCE_TYPES.contains(&ntype) {
            false
        } else {
            flags.resources
        };
        if eligible {
            let scope_ref = existing_id
                .split('/')
                .next()
                .unwrap_or("")
                .to_string();
            to_delete.push((existing_id.clone(), meta.neutral_type.clone(), scope_ref));
        }
    }

    // Mass-Tombstone Protection Guard (C3): freeze deletions when a scope drops >=50% or to 0
    // (typical of PIM expiry or RBAC shrinkage where ARG returns HTTP 200 with RBAC-trimmed rows).
    let guard_decision = super::tombstone_guard::evaluate_tombstone_guard(
        &observed_scopes,
        &existing,
        &projected_by_id,
        to_delete,
    );
    let mut inventory_reason_codes: Vec<String> = guard_decision.reason_codes.clone();
    for code in notes
        .reason_codes
        .iter()
        .cloned()
        .chain(notes.failures.iter().map(|failure| failure.code()))
    {
        push_unique(&mut inventory_reason_codes, code);
    }
    let tombstone_frozen_count = guard_decision.frozen_count;
    if !guard_decision.frozen_scopes.is_empty() {
        if let Some((arm_base, token)) = arm_access_ctx {
            for sub_id in subscriptions {
                let scope_key = scope_prefix_for_subscription(sub_id);
                if !guard_decision.frozen_scopes.contains(&scope_key) {
                    continue;
                }
                match super::tombstone_guard::verify_subscription_access_via_arm(
                    arm_base, token, sub_id,
                )
                .await
                {
                    super::tombstone_guard::SubscriptionAccessCheck::AccessDenied(_)
                    | super::tombstone_guard::SubscriptionAccessCheck::EmptyPermissions => {
                        let code = String::from("subscription_rbac_revoked_or_pim_expired");
                        if !inventory_reason_codes.contains(&code) {
                            inventory_reason_codes.push(code);
                        }
                    }
                    super::tombstone_guard::SubscriptionAccessCheck::Unverified(_) => {
                        let code = String::from("subscription_access_reverify_failed");
                        if !inventory_reason_codes.contains(&code) {
                            inventory_reason_codes.push(code);
                        }
                    }
                    super::tombstone_guard::SubscriptionAccessCheck::PermissionsPresent => {}
                }
            }
        }
        eprintln!(
            "[azure-inventory-observer] mass-tombstone guard froze {} candidate deletes across {} scope(s): {}",
            tombstone_frozen_count,
            guard_decision.frozen_scopes.len(),
            guard_decision.summary_lines.join("; ")
        );
        let alert = crate::realtime_admin_alert_bridge::AdminAlertSignal {
            dedup_key: format!(
                "inventory:tombstone-frozen:{}",
                guard_decision
                    .frozen_scopes
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            source: String::from("azure_inventory_observer"),
            severity: String::from("high"),
            scope: String::from("multi-subscription"),
            title: format!(
                "Mass-tombstone guard froze {tombstone_frozen_count} deletions across {} scope(s)",
                guard_decision.frozen_scopes.len()
            ),
            body: format!(
                "Preserved existing ontology_resource/finding/link rows because observed inventory dropped sharply ({}). Check Managed Identity RBAC or PIM activation status.",
                guard_decision.summary_lines.join("; ")
            ),
            recommended_action: String::from("verify_managed_identity_rbac_or_pim_activation"),
            requires_hil_approval: false,
        };
        seed.ensure_cycle_lock().await?;
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&[alert]);
    }
    let to_delete = guard_decision.filtered_to_delete;

    let now_iso = format_utc_rfc3339_now();
    let run_rev = format!("azure-{}:{}", lane.as_str(), current_unix_ms());
    let mut journal_entries_written = 0_usize;
    let mut links_upserted_count = 0_usize;

    // Fence: nothing below may run once another process can hold the cycle lock.
    seed.ensure_cycle_lock().await?;

    // Ensure official migration 0070 writer-protocol barrier exists if absent, never overwriting existing value.
    client
        .simple_query(
            "INSERT INTO state_kv (key, value) VALUES \
             ('ontology:writer-protocol', jsonb_build_object('schema_version', '1.0.0', 'minimum_writer_version', 1)) \
             ON CONFLICT (key) DO NOTHING",
        )
        .await?;

    let has_bitemp_table = client
        .simple_query("SELECT to_regclass('ontology_topology_bitemporal') IS NOT NULL")
        .await
        .ok()
        .and_then(|res| {
            res.rows
                .first()
                .and_then(|r| r.first())
                .and_then(|v| v.as_deref())
                .map(|s| s == "t")
        })
        .unwrap_or(false);

    // HOLE-11: Backfill cross-resource topology links (`attached_to`, `depends_on`) on ArgDeep
    // when existing DB rows were persisted before topology link extraction existed.
    let non_contains_count = links_set
        .values()
        .filter(|l| l.link_type != "contains")
        .count();
    // OPT-04: Compare non-contains topology links per observed subscription scope so a populated
    // subscription never masks an un-backfilled newly onboarded subscription.
    let needs_topology_backfill = if !flags.preserve_existing_resource_properties
        && non_contains_count > 0
    {
        let mut any_scope_missing = false;
        for scope in &observed_scopes {
            let scope_prefix_slash = format!("{scope}/");
            let expected_for_scope = links_set
                .values()
                .filter(|l| {
                    l.link_type != "contains"
                        && (l.from_id == *scope || l.from_id.starts_with(&scope_prefix_slash))
                        && (projected_by_id.contains_key(&l.from_id)
                            || existing.contains_key(&l.from_id))
                        && (projected_by_id.contains_key(&l.to_id)
                            || existing.contains_key(&l.to_id))
                })
                .count();
            if expected_for_scope == 0 {
                continue;
            }
            let eq_lit = pg_quote_literal(scope);
            let like_lit = pg_quote_literal(&format!("{scope}/%"));
            let q = format!(
                "SELECT count(*) FROM ontology_link \
                 WHERE link_type IN ('attached_to', 'depends_on') \
                   AND (from_id = {eq_lit} OR from_id LIKE {like_lit})"
            );
            let db_for_scope = client
                .simple_query(&q)
                .await
                .ok()
                .and_then(|res| {
                    res.rows
                        .first()
                        .and_then(|r| r.first())
                        .and_then(|v| v.as_deref())
                        .and_then(|s| s.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if db_for_scope < expected_for_scope {
                any_scope_missing = true;
                break;
            }
        }
        any_scope_missing
    } else {
        false
    };

    let mut pending_journal_sqls: Vec<String> = Vec::new();

    if !to_insert.is_empty()
        || !to_update.is_empty()
        || !to_delete.is_empty()
        || needs_topology_backfill
    {
        client.simple_query("BEGIN").await?;
        let tx_res: Result<(), String> = async {
            client
                .simple_query("SELECT set_config('fdai.ontology_writer_protocol', '2', true)")
                .await?;

            let tv_sql = res_type_ver
                .as_deref()
                .map(pg_quote_literal)
                .unwrap_or_else(|| String::from("NULL"));
            let cd_sql = res_cat_digest
                .as_deref()
                .map(pg_quote_literal)
                .unwrap_or_else(|| String::from("NULL"));

            for rec in to_insert.iter().chain(to_update.iter()) {
                let id_lit = pg_quote_literal(&rec.neutral_id);
                let props_str = serde_json::to_string(&rec.envelope_json)
                    .map_err(|e| format!("json encode failed: {e}"))?;
                let props_lit = pg_quote_literal(&props_str);
                let upsert_sql = format!(
                    "INSERT INTO ontology_resource (id, object_type, properties, revision, type_version, catalog_digest) \
                     VALUES ({id_lit}, 'Resource', {props_lit}::jsonb, 1, {tv_sql}, {cd_sql}) \
                     ON CONFLICT (id) DO UPDATE SET \
                       properties = EXCLUDED.properties, \
                       updated_at = NOW(), \
                       revision = ontology_resource.revision + 1 \
                     WHERE ontology_resource.properties IS DISTINCT FROM EXCLUDED.properties"
                );
                client.simple_query(&upsert_sql).await?;

                pending_journal_sqls.push(build_journal_upsert_sql(
                    rec,
                    &props_str,
                    &now_iso,
                    &run_rev,
                ));
                if matches!(
                    rec.neutral_type.as_str(),
                    "compute.vm" | "compute.vm-scale-set" | "postgresql-server" | "kubernetes-cluster"
                    | "app-service" | "database.sql" | "network.application-gateway"
                ) {
                    let st_low = rec
                        .envelope_json
                        .pointer("/properties/state")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase();
                    if matches!(st_low.as_str(), "failed" | "degraded" | "unhealthy" | "stopped" | "error") {
                        let _ = crate::operational_alert_dispatcher::dispatch_operational_alert(
                            Some(&mut client),
                            crate::operational_alert_dispatcher::OperationalAlertEvent {
                                source: String::from("azure_inventory_observer"),
                                alert_kind: String::from("resource_state_degraded"),
                                severity: if st_low == "failed" || st_low == "unhealthy" {
                                    crate::operational_alert_dispatcher::AlertSeverity::High
                                } else {
                                    crate::operational_alert_dispatcher::AlertSeverity::Medium
                                },
                                subscription_id: rec.scope_prefix.clone(),
                                resource_id: rec.neutral_id.clone(),
                                title: format!("Resource {} entered '{}' state", rec.neutral_type, st_low),
                                summary: format!("30s inventory sync observed {} in state '{}'", rec.neutral_id, st_low),
                                recommended_guard: Some(String::from("azure_health_probe_and_availability_alert")),
                                evidence_digest: format!("inv-state:{}:{}", &sha256_hex(rec.neutral_id.as_bytes())[..12], st_low),
                                observed_at: now_iso.clone(),
                            },
                        )
                        .await;
                    } else if matches!(st_low.as_str(), "running" | "succeeded" | "available" | "online") {
                        let _ = crate::operational_alert_dispatcher::resolve_operational_alert(
                            Some(&mut client),
                            "azure_inventory_observer",
                            "resource_state_degraded",
                            &rec.neutral_id,
                        )
                        .await;
                    }
                }
            }

            // Cold-start safe catalog metadata: fall back to resource metadata or NULL pair
            // (ontology_link_type_ref_pair requires both NULL or both non-NULL).
            let (eff_ltv, eff_lcd) = match (
                link_type_ver.as_deref(),
                link_cat_digest.as_deref(),
            ) {
                (Some(v), Some(d)) => (pg_quote_literal(v), pg_quote_literal(d)),
                _ => match (res_type_ver.as_deref(), res_cat_digest.as_deref()) {
                    (Some(v), Some(d)) => (pg_quote_literal(v), pg_quote_literal(d)),
                    _ => (String::from("NULL"), String::from("NULL")),
                },
            };

            let changed_ids: BTreeSet<&str> = to_insert
                .iter()
                .chain(to_update.iter())
                .map(|r| r.neutral_id.as_str())
                .collect();

            // Prune stale non-contains outbound links for updated resources and close their bitemporal edges.
            if !flags.preserve_existing_resource_properties {
                for rec in &to_update {
                    let cur_edges: BTreeSet<(&str, &str)> = links_set
                        .values()
                        .filter(|l| l.from_id == rec.neutral_id && l.link_type != "contains")
                        .map(|l| (l.link_type.as_str(), l.to_id.as_str()))
                        .collect();
                    let from_lit = pg_quote_literal(&rec.neutral_id);
                    let prev_q = format!(
                        "SELECT link_type, to_id FROM ontology_link \
                         WHERE from_id = {from_lit} AND link_type IN ('attached_to', 'depends_on')"
                    );
                    if let Ok(prev_rows) = client.simple_query(&prev_q).await {
                        for prow in prev_rows.rows {
                            if let (Some(Some(lt)), Some(Some(tid))) =
                                (prow.first(), prow.get(1))
                            {
                                if !cur_edges.contains(&(lt.as_str(), tid.as_str())) {
                                    let lt_lit = pg_quote_literal(lt);
                                    let tid_lit = pg_quote_literal(tid);
                                    let del_link_sql = format!(
                                        "DELETE FROM ontology_link \
                                         WHERE from_id = {from_lit} AND link_type = {lt_lit} AND to_id = {tid_lit}"
                                    );
                                    client.simple_query(&del_link_sql).await?;
                                    if has_bitemp_table {
                                        let now_lit = pg_quote_literal(&now_iso);
                                        let close_one = format!(
                                            "UPDATE ontology_topology_bitemporal \
                                             SET valid_to = {now_lit}::timestamptz \
                                             WHERE source_ref = {from_lit} AND relation_type = {lt_lit} \
                                               AND target_ref = {tid_lit} AND valid_to IS NULL"
                                        );
                                        client.simple_query("SAVEPOINT bitemp_prune").await?;
                                        if client.simple_query(&close_one).await.is_err() {
                                            client
                                                .simple_query("ROLLBACK TO SAVEPOINT bitemp_prune")
                                                .await?;
                                        }
                                        client
                                            .simple_query("RELEASE SAVEPOINT bitemp_prune")
                                            .await?;
                                    }
                                }
                            }
                        }
                    }
                }
            }

            for link in links_set.values() {
                let is_backfill_edge = needs_topology_backfill && link.link_type != "contains";
                if !is_backfill_edge
                    && !changed_ids.contains(link.to_id.as_str())
                    && !changed_ids.contains(link.from_id.as_str())
                {
                    continue;
                }
                let from_exists = projected_by_id.contains_key(&link.from_id)
                    || existing.contains_key(&link.from_id);
                let to_exists = projected_by_id.contains_key(&link.to_id)
                    || existing.contains_key(&link.to_id);
                if !from_exists || !to_exists {
                    continue;
                }
                let from_lit = pg_quote_literal(&link.from_id);
                let to_lit = pg_quote_literal(&link.to_id);
                let lt_lit = pg_quote_literal(&link.link_type);
                let link_sql = format!(
                    "INSERT INTO ontology_link (link_type, from_id, to_id, properties, type_version, catalog_digest) \
                     VALUES ({lt_lit}, {from_lit}, {to_lit}, '{{}}'::jsonb, {eff_ltv}, {eff_lcd}) \
                     ON CONFLICT (from_id, link_type, to_id) DO NOTHING"
                );
                client.simple_query("SAVEPOINT ins_link").await?;
                if client.simple_query(&link_sql).await.is_err() {
                    client.simple_query("ROLLBACK TO SAVEPOINT ins_link").await?;
                    client.simple_query("RELEASE SAVEPOINT ins_link").await?;
                    continue;
                }
                client.simple_query("RELEASE SAVEPOINT ins_link").await?;
                links_upserted_count += 1;

                if has_bitemp_table {
                    let sub_scope = link
                        .from_id
                        .split('/')
                        .next()
                        .filter(|s| !s.is_empty())
                        .unwrap_or("default");
                    let src_env = projected_by_id.get(&link.from_id).map(|r| &r.envelope_json);
                    let dst_env = projected_by_id.get(&link.to_id).map(|r| &r.envelope_json);
                    let mut inh_set: BTreeSet<String> = BTreeSet::new();
                    if let Some(env) = src_env {
                        for g in extract_observed_unless_inhibitors(env) {
                            inh_set.insert(g);
                        }
                    }
                    if let Some(env) = dst_env {
                        for g in extract_observed_unless_inhibitors(env) {
                            inh_set.insert(g);
                        }
                    }
                    let inh_vec: Vec<String> = inh_set.into_iter().collect();
                    let inh_json = serde_json::to_string(&inh_vec).unwrap_or_else(|_| String::from("[]"));
                    let valid_from_iso = src_env
                        .map(|e| extract_effective_valid_from_iso(e, &now_iso))
                        .unwrap_or_else(|| now_iso.clone());
                    let bitemp_gen = i64::try_from(seed.cycle_seq.saturating_add(1).max(1)).unwrap_or(1);
                    if let Ok(bitemp_sql) = build_insert_bitemporal_topology_edge_sql(
                        &BitemporalTopologyEdgeRecord {
                            subscription_id: sub_scope.to_string(),
                            source_ref: link.from_id.clone(),
                            relation_type: link.link_type.clone(),
                            target_ref: link.to_id.clone(),
                            weight: 1.0,
                            unless_inhibitors_json: inh_json,
                            graph_generation: bitemp_gen,
                            valid_from_iso,
                        },
                    ) {
                        client.simple_query("SAVEPOINT bitemp_edge").await?;
                        if client.simple_query(&bitemp_sql).await.is_err() {
                            client.simple_query("ROLLBACK TO SAVEPOINT bitemp_edge").await?;
                        }
                        client.simple_query("RELEASE SAVEPOINT bitemp_edge").await?;
                    }
                }
            }

            for (del_id, del_type, del_scope) in &to_delete {
                let id_lit = pg_quote_literal(del_id);
                // Clean up dependent ontology_finding rows before deleting the retired
                // ontology_resource so ontology_finding_resource_ref_fkey does not abort
                // the observer sync transaction. Isolate per-resource delete with a SAVEPOINT.
                client.simple_query("SAVEPOINT del_res").await?;
                let del_findings_sql = format!(
                    "DELETE FROM ontology_finding WHERE resource_ref = {id_lit}"
                );
                // W3-01: Remove incident/adjacent ontology_link rows referencing the retired resource
                // inside the same SAVEPOINT so deleted resources never leave dangling broken_links.
                let del_links_sql = format!(
                    "DELETE FROM ontology_link WHERE from_id = {id_lit} OR to_id = {id_lit}"
                );
                let del_sql = format!(
                    "DELETE FROM ontology_resource WHERE id = {id_lit} AND object_type = 'Resource'"
                );
                let del_ok = match client.simple_query(&del_findings_sql).await {
                    Ok(_) => match client.simple_query(&del_links_sql).await {
                        Ok(_) => client.simple_query(&del_sql).await.is_ok(),
                        Err(_) => false,
                    },
                    Err(_) => false,
                };
                if !del_ok {
                    client
                        .simple_query("ROLLBACK TO SAVEPOINT del_res")
                        .await?;
                    client.simple_query("RELEASE SAVEPOINT del_res").await?;
                    eprintln!(
                        "[azure-inventory-observer] skipped delete for still-referenced resource {del_id}"
                    );
                    continue;
                }
                client.simple_query("RELEASE SAVEPOINT del_res").await?;
                if has_bitemp_table {
                    if let Ok(close_sql) =
                        build_close_bitemporal_topology_edges_sql(del_scope, del_id, &now_iso)
                    {
                        client.simple_query("SAVEPOINT bitemp_edge").await?;
                        if client.simple_query(&close_sql).await.is_err() {
                            client.simple_query("ROLLBACK TO SAVEPOINT bitemp_edge").await?;
                        }
                        client.simple_query("RELEASE SAVEPOINT bitemp_edge").await?;
                    }
                }
                pending_journal_sqls.push(build_journal_delete_sql(
                    del_id,
                    del_type,
                    del_scope,
                    &now_iso,
                    &run_rev,
                ));
            }

            for jsql in &pending_journal_sqls {
                client.simple_query(jsql).await?;
                journal_entries_written += 1;
            }
            Ok(())
        }
        .await;

        match tx_res {
            Ok(()) => {
                client.simple_query("COMMIT").await?;
            }
            Err(err) => {
                let _ = client.simple_query("ROLLBACK").await;
                let _ = client.terminate().await;
                return Err(err);
            }
        }
    }

    // Measure authoritative post-sync totals from PostgreSQL.
    let counts = client
        .simple_query(
            "SELECT count(*), \
             count(*) FILTER (WHERE properties->>'type' = 'resource-group') \
             FROM ontology_resource WHERE object_type = 'Resource'",
        )
        .await?;
    let crow = counts.rows.first().map(Vec::as_slice).unwrap_or(&[]);
    let db_azure_resources_total = crow
        .first()
        .and_then(|v| v.as_deref())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let db_resource_groups_total = crow
        .get(1)
        .and_then(|v| v.as_deref())
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    let kv_key_lit = pg_quote_literal(OBSERVER_STATUS_KV_KEY);

    // Seed monotonic cycle_seq / per-lane records / bounded ring buffer from existing state_kv on first boot.
    let (mut base_seq, mut lanes, mut recent_cycles) =
        (seed.cycle_seq, seed.lanes.clone(), seed.recent_cycles.clone());
    if base_seq == 0 {
        if let Ok(prev_kv) = client
            .simple_query(&format!(
                "SELECT value::text FROM state_kv WHERE key = {kv_key_lit} LIMIT 1"
            ))
            .await
        {
            if let Some(raw_prev) = prev_kv
                .rows
                .first()
                .and_then(|r| r.first())
                .and_then(|v| v.as_deref())
            {
                if let Ok(prev_val) = serde_json::from_str::<Value>(raw_prev) {
                    base_seq = prev_val
                        .get("cycle_seq")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    if let Some(l_val) = prev_val.get("lanes") {
                        if let Ok(parsed_lanes) =
                            serde_json::from_value::<ObserverLanesSnapshot>(l_val.clone())
                        {
                            lanes = parsed_lanes;
                        }
                    }
                    if let Some(rc_val) = prev_val.get("recent_cycles") {
                        if let Ok(parsed_rc) =
                            serde_json::from_value::<Vec<LaneCycleRecord>>(rc_val.clone())
                        {
                            recent_cycles = parsed_rc;
                        }
                    }
                }
            }
        }
    }

    let next_seq = base_seq.saturating_add(1);
    let completed_epoch_ms = current_unix_ms();
    let duration_ms = if seed.started_ms > 0 && completed_epoch_ms >= seed.started_ms {
        u64::try_from(completed_epoch_ms - seed.started_ms).unwrap_or(0)
    } else {
        0
    };
    let delta_total = to_insert.len() + to_update.len() + to_delete.len();
    let cycle_record = LaneCycleRecord {
        seq: next_seq,
        lane: String::from(lane.as_str()),
        completed_at: now_iso.clone(),
        completed_epoch_ms,
        duration_ms,
        subscriptions_observed: subscriptions.len(),
        observed_resources_count: projected_by_id.len(),
        observed_resource_groups_count: rg_count,
        inserted_count: to_insert.len(),
        updated_count: to_update.len(),
        deleted_count: to_delete.len(),
        delta_total,
        db_azure_resources_total: Some(db_azure_resources_total),
        status: String::from("ok"),
    };
    match lane {
        SyncLane::ArmFast => lanes.arm_fast = Some(cycle_record.clone()),
        SyncLane::ArgDeep => lanes.arg_deep = Some(cycle_record.clone()),
    }
    recent_cycles.insert(0, cycle_record);
    recent_cycles.truncate(MAX_RECENT_CYCLES);

    let status_val = json!({
        "source": OBSERVER_SOURCE_IDENTITY,
        "lane": lane.as_str(),
        "cycle_seq": next_seq,
        "duration_ms": duration_ms,
        "fast_interval_secs": config.fast_interval_secs,
        "interval_secs": config.interval_secs,
        "synced_at": now_iso,
        "synced_epoch_ms": completed_epoch_ms,
        "subscriptions_observed": subscriptions.len(),
        "observed_resources_count": projected_by_id.len(),
        "observed_resource_groups_count": rg_count,
        "observed_role_assignments_count": role_count,
        "inserted_count": to_insert.len(),
        "updated_count": to_update.len(),
        "deleted_count": to_delete.len(),
        "delta_total": delta_total,
        "links_upserted_count": links_upserted_count,
        "journal_entries_written": journal_entries_written,
        "db_azure_resources_total": db_azure_resources_total,
        "db_resource_groups_total": db_resource_groups_total,
        "resource_groups_complete": flags.resource_groups,
        "resources_complete": flags.resources,
        "role_assignments_complete": flags.role_assignments,
        "lanes": lanes,
        "recent_cycles": recent_cycles,
    });
    let status_lit = pg_quote_literal(&status_val.to_string());
    let _ = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({kv_key_lit}, {status_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()"
        ))
        .await;

    if !flags.resources {
        let code = String::from("inventory_resources_incomplete");
        if !inventory_reason_codes.contains(&code) {
            inventory_reason_codes.push(code);
        }
    }
    if lane == SyncLane::ArgDeep && !flags.role_assignments {
        let code = String::from("role_assignments_incomplete");
        if !inventory_reason_codes.contains(&code) {
            inventory_reason_codes.push(code);
        }
    }
    // A complete ARM fallback stays healthy; an incomplete one also names why ARM ran at all.
    if let Some(cause) = notes.fallback_from {
        if !inventory_reason_codes.is_empty() {
            push_unique(&mut inventory_reason_codes, cause.code());
        }
    }
    let (inv_status, inv_coverage) = if tombstone_frozen_count > 0 {
        ("degraded", "tombstone_frozen")
    } else if !inventory_reason_codes.is_empty() {
        ("partial", "partial")
    } else {
        ("healthy", "ready")
    };
    let inv_campaign_val = json!({
        "source_id": "inventory",
        "domain": "inventory",
        "status": inv_status,
        "coverage": inv_coverage,
        "freshness": "fresh",
        "owner_agent": "Huginn",
        "lane": lane.as_str(),
        "cycle_seq": next_seq,
        "duration_ms": duration_ms,
        "observed_resources_count": projected_by_id.len(),
        "inserted_count": to_insert.len(),
        "updated_count": to_update.len(),
        "deleted_count": to_delete.len(),
        "tombstone_frozen_count": tombstone_frozen_count,
        "reason_codes": inventory_reason_codes,
        "failures": notes.failures.iter().map(|failure| failure.to_json()).collect::<Vec<_>>(),
        "fallback_from": notes.fallback_from.map(ObserverFailure::to_json),
        "observed_at": now_iso,
    });
    let outcome = if inv_status == "healthy" {
        TerminalOutcome::Success
    } else {
        TerminalOutcome::Incomplete
    };
    if let Err(err) = persist_campaign_state(&mut client, inv_campaign_val, outcome).await {
        eprintln!("[azure-inventory-observer] {err}");
    }

    super::agent_enrichment::persist_ai_agent_discovery_outcomes(
        &mut client,
        &agent_discovery_batch,
        &now_iso,
    )
    .await;

    let _ = client.terminate().await;

    // P2: Distill first-class dynamic `Change` objects + `change_targets_resource` links across 50+ subscriptions
    const MAX_INVENTORY_DELTA_IDS: usize = 1_024;
    const MAX_PERSISTED_CHANGE_NODES: usize = 256;
    let mut changed_resource_ids: Vec<String> = Vec::new();
    for rec in to_insert.iter().chain(to_update.iter()).take(MAX_INVENTORY_DELTA_IDS) {
        changed_resource_ids.push(rec.neutral_id.clone());
    }
    for (del_id, _, _) in to_delete
        .iter()
        .take(MAX_INVENTORY_DELTA_IDS.saturating_sub(changed_resource_ids.len()))
    {
        changed_resource_ids.push(del_id.clone());
    }
    if !changed_resource_ids.is_empty() {
        if let Ok(mut chg_client) = PgWireClient::checkout_pooled(&pg_cfg).await {
            for (idx, rid) in changed_resource_ids
                .iter()
                .take(MAX_PERSISTED_CHANGE_NODES)
                .enumerate()
            {
                let chg_id = format!("change:inv:{next_seq}:{idx}:{}", &sha256_hex(rid.as_bytes())[..12]);
                let chg_props = json!({
                    "name": format!("Inventory delta cycle {next_seq}"),
                    "type": "inventory.delta",
                    "target_resource_id": rid,
                    "lane": lane.as_str(),
                    "effective_at": now_iso,
                    "source": OBSERVER_SOURCE_IDENTITY,
                });
                let chg_id_lit = pg_quote_literal(&chg_id);
                let chg_props_lit = pg_quote_literal(&chg_props.to_string());
                let rid_lit = pg_quote_literal(rid);
                // HOLE-1 guard: insert Change + change_targets_resource ONLY when target resource exists
                // in ontology_resource so tombstoned/deleted resources never create dangling links.
                let ins_chg_and_lnk = format!(
                    "INSERT INTO ontology_resource (id, object_type, properties, created_at, updated_at) \
                     SELECT {chg_id_lit}, 'Change', {chg_props_lit}::jsonb, NOW(), NOW() \
                     WHERE EXISTS (SELECT 1 FROM ontology_resource r WHERE r.id = {rid_lit}) \
                     ON CONFLICT (id) DO NOTHING; \
                     INSERT INTO ontology_link (link_type, from_id, to_id, properties) \
                     SELECT 'change_targets_resource', {chg_id_lit}, r.id, '{{}}'::jsonb \
                     FROM ontology_resource r \
                     WHERE r.id = {rid_lit} \
                       AND EXISTS (SELECT 1 FROM ontology_resource c WHERE c.id = {chg_id_lit}) \
                     ON CONFLICT (from_id, link_type, to_id) DO NOTHING;"
                );
                let _ = chg_client.simple_query(&ins_chg_and_lnk).await;
            }
            PgWireClient::checkin_pooled(&pg_cfg, chg_client).await;
        }
    }

    Ok(SyncCycleReport {
        cycle_seq: next_seq,
        duration_ms,
        subscriptions_observed: subscriptions.len(),
        observed_resources_count: projected_by_id.len(),
        observed_resource_groups_count: rg_count,
        observed_role_assignments_count: role_count,
        inserted_count: to_insert.len(),
        updated_count: to_update.len(),
        deleted_count: to_delete.len(),
        links_upserted_count,
        journal_entries_written,
        db_azure_resources_total,
        db_resource_groups_total,
        lanes,
        recent_cycles,
        changed_resource_ids,
    })
}

pub(super) fn build_journal_upsert_sql(
    rec: &ProjectedResource,
    props_str: &str,
    now_iso: &str,
    run_rev: &str,
) -> String {
    let content_digest = format!("sha256:{}", sha256_hex(props_str.as_bytes()));
    let idem_raw = format!("azure-observer:{run_rev}:upsert:{}", rec.neutral_id);
    let idem_key: String = idem_raw.chars().take(500).collect();
    let obs_seed = format!("{idem_key}|{content_digest}|{now_iso}");
    let observation_id = format!("sha256:{}", sha256_hex(obs_seed.as_bytes()));
    let src_event_id: String = format!("{run_rev}:{}", rec.neutral_id)
        .chars()
        .take(500)
        .collect();
    let provider_ref: String = rec.provider_ref.chars().take(500).collect();
    let subject_ref: String = rec.neutral_id.chars().take(500).collect();
    let subject_type: String = rec.neutral_type.chars().take(500).collect();

    format!(
        "INSERT INTO inventory_observation_journal (\
         observation_id, content_digest, schema_version, idempotency_key, \
         subject_kind, observation_kind, mutation_kind, subject_ref, subject_type, \
         properties, property_mask, properties_complete, links_complete, tombstone_confirmed, \
         provider_ref, scope_ref, operation, operation_status, \
         source_identity, source_event_id, source_revision, \
         effective_at, observed_at, evidence_cutoff, recorded_at, projection_mode, ingested_at\
         ) VALUES (\
         {}, {}, '1.0.0', {}, \
         'object', 'full', 'upsert', {}, {}, \
         {}::jsonb, ARRAY[]::text[], true, false, false, \
         {}, {}, 'azure.resource_graph.observe', 'Succeeded', \
         {}, {}, {}, \
         {}::timestamptz, {}::timestamptz, {}::timestamptz, NOW(), 'shadow', NOW()\
         ) ON CONFLICT DO NOTHING",
        pg_quote_literal(&observation_id),
        pg_quote_literal(&content_digest),
        pg_quote_literal(&idem_key),
        pg_quote_literal(&subject_ref),
        pg_quote_literal(&subject_type),
        pg_quote_literal(props_str),
        pg_quote_literal(&provider_ref),
        pg_quote_literal(&rec.scope_prefix),
        pg_quote_literal(OBSERVER_SOURCE_IDENTITY),
        pg_quote_literal(&src_event_id),
        pg_quote_literal(run_rev),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
    )
}

pub(super) fn build_journal_delete_sql(
    del_id: &str,
    del_type: &str,
    scope_prefix: &str,
    now_iso: &str,
    run_rev: &str,
) -> String {
    let content_digest = format!("sha256:{}", sha256_hex(b"{}"));
    let idem_raw = format!("azure-observer:{run_rev}:delete:{del_id}");
    let idem_key: String = idem_raw.chars().take(500).collect();
    let obs_seed = format!("{idem_key}|{content_digest}|{now_iso}");
    let observation_id = format!("sha256:{}", sha256_hex(obs_seed.as_bytes()));
    let src_event_id: String = format!("{run_rev}:delete:{del_id}")
        .chars()
        .take(500)
        .collect();
    let subject_ref: String = del_id.chars().take(500).collect();
    let subject_type: String = if del_type.is_empty() {
        String::from("unknown")
    } else {
        del_type.chars().take(500).collect()
    };

    format!(
        "INSERT INTO inventory_observation_journal (\
         observation_id, content_digest, schema_version, idempotency_key, \
         subject_kind, observation_kind, mutation_kind, subject_ref, subject_type, \
         properties, property_mask, properties_complete, links_complete, tombstone_confirmed, \
         provider_ref, scope_ref, operation, operation_status, \
         source_identity, source_event_id, source_revision, \
         effective_at, observed_at, evidence_cutoff, recorded_at, projection_mode, ingested_at\
         ) VALUES (\
         {}, {}, '1.0.0', {}, \
         'object', 'tombstone', 'delete', {}, {}, \
         '{{}}'::jsonb, ARRAY[]::text[], false, false, true, \
         NULL, {}, 'azure.resource_graph.tombstone', 'Deleted', \
         {}, {}, {}, \
         {}::timestamptz, {}::timestamptz, {}::timestamptz, NOW(), 'shadow', NOW()\
         ) ON CONFLICT DO NOTHING",
        pg_quote_literal(&observation_id),
        pg_quote_literal(&content_digest),
        pg_quote_literal(&idem_key),
        pg_quote_literal(&subject_ref),
        pg_quote_literal(&subject_type),
        pg_quote_literal(scope_prefix),
        pg_quote_literal(OBSERVER_SOURCE_IDENTITY),
        pg_quote_literal(&src_event_id),
        pg_quote_literal(run_rev),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
        pg_quote_literal(now_iso),
    )
}

pub(super) fn current_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}
