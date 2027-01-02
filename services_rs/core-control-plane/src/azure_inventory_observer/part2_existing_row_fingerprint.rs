// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part2_existing_row_fingerprint` split from `azure_inventory_observer`.

#[allow(unused_imports)]
use super::*;
use super::deletions::DeletionMemory;
use super::discovery_progress::RelationStep;
use super::link_reconcile::{self, CatalogPins};
use super::mapped_links;
use super::outcome::{
    persist_campaign_state, push_unique, FailureKind, FailureSource, ObserverFailure,
    TerminalOutcome, STATE_STORE_ERROR_PREFIX,
};
use super::tombstone_guard::SubscriptionAccessCheck;

/// What a cycle must report besides its rows.
#[derive(Default)]
pub(super) struct CycleNotes {
    reason_codes: Vec<String>,
    /// Constraints and query failures met during the cycle.
    failures: Vec<ObserverFailure>,
    /// The Resource Graph failure that made this an ARM listing cycle.
    fallback_from: Option<ObserverFailure>,
    /// Scopes whose inherited role assignments were read, so a missing one is gone.
    inherited_roles_read: BTreeSet<String>,
    /// Resource groups that a narrowed scan covers, by subscription.
    scanned_groups: BTreeMap<String, Vec<String>>,
    /// Shows the first discovery. It never changes what a cycle does.
    discovery: super::DiscoveryProgress,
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

/// Whether the record holds, or held before it was cut to its size limit, the Azure properties.
fn properties_were_read(envelope: &Value) -> bool {
    let inner = &envelope["properties"];
    inner["_truncated"] == json!(true)
        || inner["properties"].as_object().is_some_and(|fields| !fields.is_empty())
}

fn is_being_deleted(envelope: &Value) -> bool {
    envelope["properties"]["state"].as_str().is_some_and(|state| state.eq_ignore_ascii_case("deleting"))
}

/// Read the stored rows that `filter` selects.
/// Adds the stored resources that Azure lists.
async fn load_existing(
    client: &mut PgWireClient,
    filter: &str,
    with_settings: &BTreeSet<String>,
    existing: &mut HashMap<String, ExistingRowMeta>,
) -> Result<(), String> {
    let sql = format!(
        "SELECT id, properties::text, (updated_at > NOW() - INTERVAL '5 minutes') AS is_recent, revision::text \
         FROM ontology_resource WHERE object_type = 'Resource' AND ({filter}) \
           AND NOT starts_with(coalesce(properties->>'type', ''), '{}')",
        super::kubernetes_snapshot::TYPE_PREFIX
    );
    for row in client.simple_query(&sql).await?.rows {
        let (Some(Some(id)), Some(Some(raw))) = (row.first(), row.get(1)) else { continue };
        let Ok(envelope) = serde_json::from_str::<Value>(raw) else { continue };
        let recent = row.get(2).and_then(|v| v.as_deref()).map(str::trim);
        let meta = ExistingRowMeta {
            neutral_type: String::from(envelope["type"].as_str().unwrap_or("")),
            fingerprint: existing_row_fingerprint(&envelope),
            updated_recently: recent.is_some_and(|s| matches!(s, "t" | "true" | "TRUE" | "1")),
            has_properties: properties_were_read(&envelope),
            settings: with_settings.contains(id).then(|| super::setting_growth::SettingsApart::of(&envelope)),
            being_deleted: is_being_deleted(&envelope),
            state: String::from(envelope["properties"]["state"].as_str().unwrap_or("")),
            revision: row.get(3).and_then(|v| v.as_deref()).and_then(|v| v.trim().parse().ok()),
        };
        existing.insert(id.clone(), meta);
    }
    Ok(())
}

/// The scopes that a lane read before. What it finds in any other scope was there already.
async fn scopes_read_before(client: &mut PgWireClient, lane: SyncLane) -> BTreeSet<String> {
    let sql = format!(
        "SELECT jsonb_object_keys(value->'{}') FROM state_kv WHERE key = {}",
        scopes_read_key(lane),
        pg_quote_literal(OBSERVER_STATUS_KV_KEY)
    );
    let stored = client.simple_query(&sql).await.map(|result| result.rows).unwrap_or_default();
    stored.into_iter().filter_map(|row| row.into_iter().next().flatten()).collect()
}

const fn scopes_read_key(lane: SyncLane) -> &'static str {
    match lane {
        SyncLane::ArmFast => "scopes_read",
        SyncLane::ArgDeep => "scopes_read_in_depth",
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct CompletenessFlags {
    pub(super) resource_groups: bool,
    pub(super) subscriptions: bool,
    pub(super) resources: bool,
    pub(super) subnets: bool,
    pub(super) role_assignments: bool,
    /// False when the scan is limited to resource groups, because no definition belongs to one.
    pub(super) role_definitions: bool,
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
            let none = BTreeSet::new();
            self.tell_lost_rights(&arm_base, token, &super::lost_rights::Read { rows: &[], read_scopes: &none, judged: &none, chosen: None }).await;
            return Err(String::from(
                "no enabled Azure subscriptions discovered for current identity",
            ));
        }

        self.prepare_discovery(&arm_base, token, &subscriptions, &rg_allow_map).await;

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
            let discovery = self.discovery.clone();
            join_set.spawn(async move {
                let _permit = permit_sem.acquire_owned().await.ok();
                discovery.subscription_started(&sub_id);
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
                                discovery.groups_found(&sub_id, std::slice::from_ref(&val));
                                rg_rows.push(val);
                            }
                            // The answer is complete without a group that was deleted.
                            Err(err) if super::tombstone_guard::group_is_gone(&err) => continue,
                            Err(err) => {
                                rgs_ok = false;
                                push_unique(&mut scoped_failures, ObserverFailure::classify(&err));
                                last_err = Some(err);
                            }
                        }
                        let rg_res_url = format!(
                            "{arm_base_owned}/subscriptions/{sub_id}/resourceGroups/{rg}/resources?api-version=2021-04-01"
                        );
                        match list_arm_pages(&rg_res_url, &token_owned, allow_loopback, |rows| {
                            discovery.resources_found(&sub_id, rows);
                        })
                        .await
                        {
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
                    list_arm_pages(&rg_url, &token_owned, allow_loopback, |rows| {
                        discovery.groups_found(&sub_id, rows);
                    }),
                    list_arm_pages(&res_url, &token_owned, allow_loopback, |rows| {
                        discovery.resources_found(&sub_id, rows);
                    }),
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
            scanned_groups: rg_allow_map.clone(),
            fallback_from,
            discovery: self.discovery.clone(),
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
            // The resources decide: without them the subscription was not read.
            let read_failure = res_res.as_ref().err().map(|err| ObserverFailure::classify(err));
            self.discovery.subscription_ended(&sub_id, read_failure);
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
        self.discovery.resources_listed();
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
                role_definitions: false,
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

    /// One query of a cycle. A long cycle can outlive its token, and only the queries at its start
    /// repeat the whole cycle.
    pub(super) async fn query_with_renewal(
        &self,
        arm_base: &str,
        token: &str,
        subscriptions: &[String],
        kql: &str,
    ) -> Result<ArgQueryPageResult, String> {
        let refused = match query_arg_paginated(arm_base, token, subscriptions, kql).await {
            Err(error) if error.contains("ARM HTTP 401") => error,
            other => return other,
        };
        match self.acquire_cached_arm_token(true).await {
            Ok(renewed) => query_arg_paginated(arm_base, &renewed, subscriptions, kql).await,
            Err(_) => Err(refused),
        }
    }

    async fn tell_lost_rights(&self, arm_base: &str, token: &str, read: &super::lost_rights::Read<'_>) {
        let Some(pg_cfg) = self.config.database_url.as_deref().and_then(|dsn| PgConnectionConfig::from_dsn(dsn).ok()) else { return };
        if let Err(err) = super::lost_rights::tell_lost_rights(&pg_cfg, arm_base, token, read).await {
            eprintln!("[azure-inventory-observer] the roles of FDAI itself not judged: {err}");
        }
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

        let mut notes = CycleNotes {
            scanned_groups: super::rg_allowlist_map(&saved_specs),
            discovery: self.discovery.clone(),
            ..CycleNotes::default()
        };
        self.discovery.relation_step(RelationStep::Groups);
        let containers = query_arg_paginated(&arm_base, token, &subscriptions, &containers_kql).await;
        self.discovery.relation_step(RelationStep::Resources);
        let resources =
            query_arg_pages(&arm_base, token, &subscriptions, &resources_kql, |rows, total| {
                self.discovery.relation_rows_read(rows, total);
            })
            .await;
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
                self.discovery.relations_unavailable();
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
        self.discovery.relation_step(RelationStep::Access);
        let role_assignments = match self.query_with_renewal(&arm_base, token, &subscriptions, &authz_kql)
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

        self.discovery.relation_step(RelationStep::Changes);
        let (recent_changes, change_errors) = self.read_changes(&arm_base, token, &subscriptions).await;
        for err in &change_errors {
            note_query_failure("recent_changes", err);
        }
        self.discovery.relation_step(RelationStep::Security);
        let defender_assessments = match self.query_with_renewal(&arm_base, token, &subscriptions, crate::subscription_shield_collector::DEFENDER_ASSESSMENTS_KQL)
        .await
        {
            Ok(res) => Some(res),
            Err(err) => {
                note_query_failure("defender_assessments", &err);
                None
            }
        };
        let policy_noncompliant = match self.query_with_renewal(&arm_base, token, &subscriptions, crate::subscription_shield_collector::POLICY_NONCOMPLIANT_KQL)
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
        let read_scopes = super::delta_changes::read_scopes(&subscriptions, &all_rows);
        // A scan limited to resource groups leaves the subscription and what is above it out.
        let whole_subscriptions: Vec<String> = subscriptions
            .iter()
            .filter(|id| {
                !saved_specs.iter().any(|spec| {
                    spec.resource_groups.is_some()
                        && spec.subscription_id.trim().eq_ignore_ascii_case(id)
                })
            })
            .cloned()
            .collect();
        self.discovery.relation_step(RelationStep::InheritedAccess);
        let (inherited, read) = super::inherited_roles::read_inherited_roles(
            &arm_base,
            token,
            self.config.allow_loopback_test,
            &whole_subscriptions,
        )
        .await;
        if read.len() < whole_subscriptions.len() {
            notes.reason_codes.push(String::from("inherited_role_assignments_query_failed"));
        }
        let mut roles_read = read.clone();
        notes.inherited_roles_read = read;
        // A scan that no longer covers a whole subscription drops the roles stored from above it,
        // as it drops every other assignment outside its resource groups.
        notes.inherited_roles_read.extend(
            subscriptions
                .iter()
                .filter(|id| !whole_subscriptions.contains(id))
                .map(|id| scope_prefix_for_subscription(id)),
        );
        all_rows.extend(inherited);
        self.discovery.relation_step(RelationStep::Settings);
        super::setting_reads::add_observed_settings(
            &self.setting_reads,
            &arm_base,
            token,
            self.config.allow_loopback_test,
            &subscriptions,
            &super::setting_reads::changed_resources(self.config.database_url.as_deref()).await,
            &super::setting_reads::stored_settings(&self.setting_reads, self.config.database_url.as_deref()).await,
            &mut all_rows,
        )
        .await;
        let dsn = self.config.database_url.as_deref();
        if let Err(error) =
            super::recovery_points::store_recovery_points(dsn, &arm_base, token, &subscriptions).await
        {
            eprintln!("[azure-inventory-observer] recovery points not stored: {error}");
        }
        if let Err(error) = super::software_inventory::store_software(dsn, &arm_base, token, &subscriptions, &read_scopes).await {
            eprintln!("[azure-inventory-observer] installed software not stored: {error}");
        }
        if let Err(error) = super::software_inventory::store_scale_sets(dsn, &arm_base, token, &subscriptions, &read_scopes).await {
            eprintln!("[azure-inventory-observer] scale set instances not stored: {error}");
        }
        if let Some(found) = &defender_assessments {
            if let Err(error) = super::software_inventory::store_registry_images(dsn, &found.rows, found.complete).await {
                eprintln!("[azure-inventory-observer] registry images not stored: {error}");
            }
        }

        self.discovery.relation_step(RelationStep::Saving);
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
                role_definitions: role_assignments.complete
                    && saved_specs.iter().all(|spec| spec.resource_groups.is_none()),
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
                super::delta_changes::end_unauthorized_changes_without_change_management(&pg_cfg).await;
                if let Err(err) = store_cluster_snapshots(&pg_cfg).await {
                    eprintln!("[azure-inventory-observer] cluster snapshots not stored: {err}");
                }
                roles_read.retain(|scope| role_assignments.complete && read_scopes.contains(scope) && !report.frozen_scopes.contains(scope));
                let is_chosen = !saved_specs.is_empty() || !self.config.subscription_ids.is_empty();
                let read = super::lost_rights::Read {
                    rows: &all_rows,
                    read_scopes: &read_scopes,
                    judged: &roles_read,
                    chosen: is_chosen.then_some(subscriptions.as_slice()),
                };
                self.tell_lost_rights(&arm_base, token, &read).await;
                let judged_scopes = read_scopes.difference(&report.frozen_scopes).cloned().collect();
                let changed = recent_changes.iter().flat_map(|read| &read.page.rows);
                if let Err(err) = super::exposure_alerts::tell_new_exposures(
                    &pg_cfg, &all_rows, changed, &judged_scopes, resources.complete, &now_iso,
                )
                .await
                {
                    eprintln!("[azure-inventory-observer] what is open to the internet not judged: {err}");
                }
                for read in &recent_changes {
                    let own = self.own_updates(&pg_cfg, &arm_base, &read.page.rows).await;
                    let arg_changed =
                        super::change_window::store_changes(&pg_cfg, read, report.cycle_seq, &now_iso, &own).await;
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
                let (mut pol_rows, pol_complete) = policy_noncompliant
                    .map(|r| (r.rows, r.complete))
                    .unwrap_or_else(|| (Vec::new(), false));
                super::policy_names::name_policies(&arm_base, token, &mut pol_rows).await;
                if !def_rows.is_empty() || !pol_rows.is_empty() || def_complete || pol_complete {
                    // A scope that lost most of its resources was not read, whatever Azure returned.
                    let read_scopes = read_scopes.difference(&report.frozen_scopes).cloned().collect();
                    let _ = super::delta_changes::persist_cloud_security_posture_findings(
                        &pg_cfg,
                        &def_rows,
                        def_complete,
                        &pol_rows,
                        pol_complete,
                        &read_scopes,
                        &now_iso,
                    )
                    .await;
                }
            }
        }
        Ok(report)
    }
}

pub(crate) async fn store_cluster_snapshots(pg_cfg: &PgConnectionConfig) -> Result<(), String> {
    let mut client = PgWireClient::connect(pg_cfg).await?;
    let pins = CatalogPins::load(&mut client).await?;
    let stored = super::kubernetes_snapshot::store_snapshots(&mut client, &pins).await;
    let _ = client.terminate().await;
    stored.map(|_| ())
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
    // Resources whose properties this cycle returned. A stored record of a large resource leaves
    // its properties out, so this cannot be told from the record.
    let mut read_ids: BTreeSet<String> = BTreeSet::new();

    for row in rows {
        let (recs, links) = project_arg_row(row);
        let properties_read =
            row["properties"].as_object().is_some_and(|fields| !fields.is_empty());
        for rec in recs {
            if properties_read {
                read_ids.insert(rec.neutral_id.clone());
            }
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

    // The mappings may resolve names, so they need every resource of the generation.
    let mut mapping_ids: HashMap<link_reconcile::LinkKey, &'static str> = HashMap::new();
    if flags.resources && !flags.preserve_existing_resource_properties {
        for (key, (link, mapping_id)) in mapped_links::project_mapped_links(rows, links_set.values()) {
            mapping_ids.insert(key.clone(), mapping_id);
            links_set.entry(key).or_insert(link);
        }
    }

    if lane == SyncLane::ArgDeep {
        notes.discovery.relations_found(links_set.values());
    }

    let pins = CatalogPins::load(&mut client).await?;

    // Load existing Resource rows for observed subscription scopes, and the ones that belong to no
    // subscription, such as a built-in role definition.
    let with_settings: BTreeSet<String> = projected_by_id
        .iter()
        .filter(|(_, rec)| super::setting_growth::has_settings(&rec.envelope_json))
        .map(|(id, _)| id.clone())
        .collect();
    let mut existing: HashMap<String, ExistingRowMeta> = HashMap::new();
    for scope in &observed_scopes {
        let eq_lit = pg_quote_literal(scope);
        let like_lit = pg_quote_literal(&format!("{scope}/%"));
        load_existing(&mut client, &format!("id = {eq_lit} OR id LIKE {like_lit}"), &with_settings, &mut existing).await?;
    }
    let in_observed_scope = |id: &str| observed_scopes.contains(id.split('/').next().unwrap_or(""));
    let elsewhere: Vec<String> = projected_by_id
        .keys()
        .filter(|id| !in_observed_scope(id))
        .map(|id| pg_quote_literal(id))
        .collect();
    let tenant_scope = pg_quote_literal(&format!("{}/%", scope_prefix_for_subscription("unknown")));
    let mut unscoped = format!(
        "id LIKE {tenant_scope} AND properties->>'type' = 'authorization.role-definition'"
    );
    if !elsewhere.is_empty() {
        unscoped.push_str(&format!(" OR id IN ({})", elsewhere.join(", ")));
    }
    load_existing(&mut client, &unscoped, &with_settings, &mut existing).await?;
    let known_scopes = scopes_read_before(&mut client, lane).await;
    let newer_states = super::state_watch::recently_changed(&mut client, seed.started_ms).await;

    let now_ms = current_unix_ms();
    let stored_memory = DeletionMemory::load(&mut client).await?;
    let mut memory = stored_memory.clone();
    memory.skip_stop(now_ms);
    if lane == SyncLane::ArgDeep {
        memory.note_graph_rows(projected_by_id.keys(), now_ms);
        projected_by_id.retain(|id, _| existing.contains_key(id) || !memory.is_deleted(id, now_ms));
    }

    link_reconcile::start_at_parent(&mut links_set, |id| {
        projected_by_id
            .get(id)
            .map(|r| r.neutral_type.clone())
            .or_else(|| existing.get(id).map(|row| row.neutral_type.clone()))
    });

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
                // Resource Graph still calls a group healthy minutes after its deletion began. Only the
                // direct listing says when a deletion ended without removing the group. Taking both at
                // their word records a change in every cycle until the group is gone.
                if lane == SyncLane::ArgDeep
                    && rec.neutral_type == "resource-group"
                    && prev.being_deleted
                    && !is_being_deleted(&rec.envelope_json)
                {
                    continue;
                }
                // The lane that reads only states saw a change after this lane asked Azure, or just before,
                // when Resource Graph can still return the state before it. The next cycle compares again.
                let state = rec.envelope_json["properties"]["state"].as_str().unwrap_or("");
                if prev.state != state && newer_states.contains(&rec.neutral_id) {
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
            match super::inherited_roles::scope_of_inherited(existing_id) {
                Some(scope) => {
                    lane == SyncLane::ArgDeep && notes.inherited_roles_read.contains(scope)
                }
                None => flags.role_assignments,
            }
        } else if ntype == "network.subnet" {
            flags.subnets
        } else if ntype == "authorization.role-definition" {
            // Resource Graph returns the definitions with the assignments. One that belongs to no
            // subscription goes only when every subscription answered.
            lane == SyncLane::ArgDeep
                && flags.role_definitions
                && observed_scopes.iter().all(|scope| projected_by_id.contains_key(scope))
        } else if ntype == "kubernetes-node-pool" {
            // The cluster lists its pools, so only a cluster that was read can show that one is gone.
            super::deletions::parent_of_nested(existing_id).is_some_and(|cluster| read_ids.contains(cluster))
        } else if NON_TOP_LEVEL_RESOURCE_TYPES.contains(&ntype) {
            // Only Resource Graph returns properties, so it returned this one before.
            lane == SyncLane::ArgDeep && flags.resources && meta.has_properties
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
    let candidates = to_delete;
    let guard = |released: &BTreeSet<String>| {
        super::tombstone_guard::evaluate_tombstone_guard(
            &observed_scopes,
            &existing,
            &projected_by_id,
            candidates.clone(),
            released,
        )
    };
    let mut guard_decision = guard(&BTreeSet::new());
    let held_long_enough = memory.hold(lane, &observed_scopes, &guard_decision.frozen_scopes, now_ms);
    let mut access: HashMap<String, SubscriptionAccessCheck> = HashMap::new();
    if let (false, Some((arm_base, token))) = (guard_decision.frozen_scopes.is_empty(), arm_access_ctx) {
        for sub_id in subscriptions {
            let scope_key = scope_prefix_for_subscription(sub_id);
            if guard_decision.frozen_scopes.contains(&scope_key) {
                let groups = notes.scanned_groups.get(&sub_id.to_ascii_lowercase());
                let check = super::tombstone_guard::verify_scan_access_via_arm(
                    arm_base,
                    token,
                    sub_id,
                    groups.map_or(&[], Vec::as_slice),
                )
                .await;
                access.insert(scope_key, check);
            }
        }
        // An identity that reads the whole scope sees every resource that exists.
        let released: BTreeSet<String> = held_long_enough
            .into_iter()
            .filter(|scope| access.get(scope) == Some(&SubscriptionAccessCheck::FullRead))
            .collect();
        if !released.is_empty() {
            eprintln!(
                "[azure-inventory-observer] confirmed a mass deletion in {released:?}: \
                 the identity can read the whole scope"
            );
            guard_decision = guard(&released);
        }
    }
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
        for scope in &guard_decision.frozen_scopes {
            let code = match access.get(scope) {
                Some(SubscriptionAccessCheck::AccessDenied(_) | SubscriptionAccessCheck::EmptyPermissions) => {
                    "subscription_rbac_revoked_or_pim_expired"
                }
                Some(SubscriptionAccessCheck::Unverified(_)) => "subscription_access_reverify_failed",
                Some(SubscriptionAccessCheck::PartialRead) => "subscription_access_is_partial",
                Some(SubscriptionAccessCheck::FullRead) | None => continue,
            };
            push_unique(&mut inventory_reason_codes, String::from(code));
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
            title: format!("{tombstone_frozen_count} resources disappeared suddenly, so none is marked as deleted"),
            body: String::from("They may not be deleted. FDAI may have lost its right to read them, so the records stay."),
            korean: Some((
                format!("리소스 {tombstone_frozen_count}개가 갑자기 보이지 않아 삭제 처리를 멈췄습니다"),
                String::from("실제 삭제가 아니라 조회 권한이 사라졌을 수 있어 기존 기록을 남겨 두었습니다."),
            )),
            recommended_action: String::from("verify_managed_identity_rbac_or_pim_activation"),
            target: String::new(),
            requires_hil_approval: false,
        };
        seed.ensure_cycle_lock().await?;
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&[alert]);
    }
    let mut to_delete = guard_decision.filtered_to_delete;
    if !guard_decision.frozen_scopes.is_empty() {
        to_delete.retain(|(id, _, _)| in_observed_scope(id));
    }
    if flags.resource_groups {
        let deleted: BTreeSet<&str> = to_delete.iter().map(|(id, _, _)| id.as_str()).collect();
        let gone = |id: &str| {
            !projected_by_id.contains_key(id) && (deleted.contains(id) || !existing.contains_key(id))
        };
        let eligible = |id: &str, meta: &ExistingRowMeta| {
            !projected_by_id.contains_key(id)
                && !deleted.contains(id)
                && !(flags.skip_recent_tombstones && meta.updated_recently)
                && !guard_decision.frozen_scopes.contains(id.split('/').next().unwrap_or(""))
        };
        let parts = super::deletions::orphans(&existing, eligible, gone, flags.resources);
        to_delete.extend(parts);
    }
    let to_delete = to_delete;
    let mut deleted_ids: Vec<String> = Vec::new();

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

    // Compare stored links with observed ones, so links lost to an earlier failure, a new link
    // type, or a newly onboarded subscription are repaired without waiting for a resource change.
    let endpoint_exists =
        |id: &String| projected_by_id.contains_key(id) || existing.contains_key(id);
    // Only resources whose properties were read in this cycle can show that their link is gone. A
    // changed resource shows it alone, except for a mapped link, whose target may be out of sight.
    read_ids.extend(
        projected_by_id
            .values()
            .filter(|r| r.envelope_json.pointer("/properties/properties").is_some_and(|p| {
                p.as_object().is_some_and(|fields| !fields.is_empty())
            }))
            .map(|r| r.neutral_id.clone()),
    );
    let updated_ids: BTreeSet<&str> = to_update.iter().map(|r| r.neutral_id.as_str()).collect();
    let contained: BTreeSet<&str> = links_set
        .values()
        .filter(|l| l.link_type == "contains")
        .map(|l| l.to_id.as_str())
        .collect();
    let link_plan = link_reconcile::plan_links(
        &mut client,
        &observed_scopes,
        &links_set,
        &pins,
        |l| {
            // The fast lane sees too few properties to prove a cross-resource link.
            (l.link_type == "contains" || !flags.preserve_existing_resource_properties)
                && endpoint_exists(&l.from_id)
                && endpoint_exists(&l.to_id)
        },
        |(from, link_type, to), mapped| {
            if link_type == "contains" {
                // A resource has one container, which its id names.
                return lane == SyncLane::ArgDeep && contained.contains(to.as_str());
            }
            !flags.preserve_existing_resource_properties
                && read_ids.contains(from.as_str())
                && ((flags.resources && read_ids.contains(to.as_str()))
                    || (!mapped && updated_ids.contains(from.as_str())))
        },
    )
    .await?;
    let (mut links_to_write, links_stale) = (link_plan.write, link_plan.stale);
    let unpinned_resources =
        link_reconcile::count_unpinned_resources(&mut client, &observed_scopes, &pins).await?;
    let unclassified = link_reconcile::count_unclassified(&mut client, &observed_scopes).await?;
    let mut link_failures: Vec<String> = Vec::new();

    let mut pending_journal_sqls: Vec<String> = Vec::new();

    if !to_insert.is_empty()
        || !to_update.is_empty()
        || !to_delete.is_empty()
        || !links_to_write.is_empty()
        || !links_stale.is_empty()
        || unpinned_resources > 0
        || unclassified > 0
    {
        client.simple_query("BEGIN").await?;
        let tx_res: Result<(), String> = async {
            client
                .simple_query("SELECT set_config('fdai.ontology_writer_protocol', '2', true)")
                .await?;

            let (tv_sql, cd_sql) = pins.resource_sql();
            if unpinned_resources > 0 {
                link_reconcile::pin_resources(&mut client, &observed_scopes, &pins).await?;
            }

            for rec in to_insert.iter().chain(to_update.iter()) {
                let id_lit = pg_quote_literal(&rec.neutral_id);
                let props_str = serde_json::to_string(&rec.envelope_json)
                    .map_err(|e| format!("json encode failed: {e}"))?;
                let props_lit = pg_quote_literal(&props_str);
                // Another writer changed the row since it was compared: the next cycle compares again.
                let unchanged = existing
                    .get(&rec.neutral_id)
                    .and_then(|row| row.revision)
                    .map_or_else(String::new, |revision| format!(" AND ontology_resource.revision = {revision}"));
                let upsert_sql = format!(
                    "INSERT INTO ontology_resource (id, object_type, properties, revision, type_version, catalog_digest) \
                     VALUES ({id_lit}, 'Resource', {props_lit}::jsonb, 1, {tv_sql}, {cd_sql}) \
                     ON CONFLICT (id) DO UPDATE SET \
                       properties = EXCLUDED.properties, \
                       type_version = COALESCE(EXCLUDED.type_version, ontology_resource.type_version), \
                       catalog_digest = COALESCE(EXCLUDED.catalog_digest, ontology_resource.catalog_digest), \
                       updated_at = NOW(), \
                       revision = ontology_resource.revision + 1 \
                     WHERE ontology_resource.properties IS DISTINCT FROM EXCLUDED.properties{unchanged}"
                );
                // A row that already says the same is no new observation.
                if client.simple_query(&upsert_sql).await?.command_tag != "INSERT 0 0" {
                    pending_journal_sqls.push(build_journal_upsert_sql(
                        rec,
                        &props_str,
                        &now_iso,
                        &run_rev,
                    ));
                    super::state_watch::tell_resource_state(
                        &mut client,
                        &rec.neutral_id,
                        &rec.neutral_type,
                        &rec.scope_prefix,
                        rec.envelope_json.pointer("/properties/state").and_then(Value::as_str).unwrap_or(""),
                    )
                    .await;
                }
            }

            link_reconcile::classify_resources(&mut client, &observed_scopes).await?;

            let changed_ids: BTreeSet<&str> = to_insert
                .iter()
                .chain(to_update.iter())
                .map(|r| r.neutral_id.as_str())
                .collect();

            // Remove the links that this cycle disproved and close their bitemporal edges.
            for key in &links_stale {
                link_reconcile::delete_link(&mut client, key).await?;
                if has_bitemp_table {
                    let close_one = format!(
                        "UPDATE ontology_topology_bitemporal \
                         SET valid_to = GREATEST({}::timestamptz, valid_from + INTERVAL '1 millisecond') \
                         WHERE source_ref = {} AND relation_type = {} \
                           AND target_ref = {} AND valid_to IS NULL",
                        pg_quote_literal(&now_iso),
                        pg_quote_literal(&key.0),
                        pg_quote_literal(&key.1),
                        pg_quote_literal(&key.2),
                    );
                    client.simple_query("SAVEPOINT bitemp_prune").await?;
                    if client.simple_query(&close_one).await.is_err() {
                        client.simple_query("ROLLBACK TO SAVEPOINT bitemp_prune").await?;
                    }
                    client.simple_query("RELEASE SAVEPOINT bitemp_prune").await?;
                }
            }

            // A changed resource also refreshes the bitemporal edges of its stored links.
            links_to_write.extend(
                links_set
                    .iter()
                    .filter(|(_, l)| {
                        (changed_ids.contains(l.to_id.as_str())
                            || changed_ids.contains(l.from_id.as_str()))
                            && endpoint_exists(&l.from_id)
                            && endpoint_exists(&l.to_id)
                    })
                    .map(|(key, _)| key.clone()),
            );
            for (key, link) in links_set.iter().filter(|(key, _)| links_to_write.contains(*key)) {
                client.simple_query("SAVEPOINT ins_link").await?;
                match link_reconcile::write_link(&mut client, link, mapping_ids.get(key).copied(), &pins).await {
                    Ok(written) => links_upserted_count += usize::from(written),
                    Err(err) => {
                        client.simple_query("ROLLBACK TO SAVEPOINT ins_link").await?;
                        client.simple_query("RELEASE SAVEPOINT ins_link").await?;
                        link_failures.push(format!("{}: {err}", link.link_type));
                        continue;
                    }
                }
                client.simple_query("RELEASE SAVEPOINT ins_link").await?;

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
                deleted_ids.push(del_id.clone());
                let _ = crate::operational_alert_dispatcher::resolve_operational_alert(
                    Some(&mut client),
                    "azure_inventory_observer",
                    "resource_state_degraded",
                    del_id,
                )
                .await;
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

        let tx_res = match tx_res {
            Ok(()) => client.simple_query("COMMIT").await.map(|_| ()),
            Err(err) => Err(err),
        };
        match tx_res {
            Ok(()) => {}
            Err(err) => {
                // The alerts that ended in this transaction are open again.
                crate::operational_alert_dispatcher::forget_ended_alerts();
                let _ = client.simple_query("ROLLBACK").await;
                let _ = client.terminate().await;
                return Err(err);
            }
        }
    }

    // An edge is stored with the scope of its source, so a deleted resource can have edges in every
    // scope. The deep lane also closes what an earlier version left open.
    if has_bitemp_table && (lane == SyncLane::ArgDeep || !deleted_ids.is_empty()) {
        let sql = link_reconcile::close_ended_edges_sql(&now_iso);
        if let Err(err) = client.simple_query(&sql).await {
            eprintln!("[azure-inventory-observer] topology history not closed: {err}");
        }
    }

    if lane == SyncLane::ArmFast {
        memory.note_arm_listing(&deleted_ids, |id| projected_by_id.contains_key(id), in_observed_scope, now_ms);
    }
    if memory != stored_memory {
        memory.save(&mut client).await?;
    }
    let deletes_failed = to_delete.len() - deleted_ids.len();

    // Measure authoritative post-sync totals from PostgreSQL.
    let counts = client
        .simple_query(
            "SELECT count(*), \
             count(*) FILTER (WHERE properties->>'type' = 'resource-group') \
             FROM ontology_resource WHERE object_type = 'Resource' \
               AND NOT starts_with(coalesce(properties->>'type', ''), 'kubernetes.')",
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
    let delta_total = to_insert.len() + to_update.len() + deleted_ids.len();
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
        deleted_count: deleted_ids.len(),
        delta_total,
        db_azure_resources_total: Some(db_azure_resources_total),
        status: String::from(if link_failures.is_empty() && deletes_failed == 0 { "ok" } else { "partial" }),
    };
    match lane {
        SyncLane::ArmFast => lanes.arm_fast = Some(cycle_record.clone()),
        SyncLane::ArgDeep => lanes.arg_deep = Some(cycle_record.clone()),
    }
    recent_cycles.insert(0, cycle_record);
    recent_cycles.truncate(MAX_RECENT_CYCLES);

    // When each subscription was last read. The time of its newest change does not tell, because an
    // unchanged subscription is read just as often. A listing that broke off may lack any of them, and
    // the guard freezes a subscription of which only a part came back.
    let scopes_read: serde_json::Map<String, Value> = subscriptions
        .iter()
        .map(|id| super::scope_prefix_for_subscription(id))
        .filter(|scope| {
            flags.resources
                && !guard_decision.frozen_scopes.contains(scope)
                && projected_by_id.keys().any(|id| id.split('/').next() == Some(scope.as_str()))
        })
        .map(|scope| (scope, json!(completed_epoch_ms)))
        .collect();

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
        "deleted_count": deleted_ids.len(),
        "delta_total": delta_total,
        "links_upserted_count": links_upserted_count,
        "links_mapped_count": mapping_ids.len(),
        "links_removed_count": links_stale.len(),
        "link_failures_count": link_failures.len(),
        "delete_failures_count": deletes_failed,
        "journal_entries_written": journal_entries_written,
        "db_azure_resources_total": db_azure_resources_total,
        "db_resource_groups_total": db_resource_groups_total,
        "resource_groups_complete": flags.resource_groups,
        "resources_complete": flags.resources,
        "role_assignments_complete": flags.role_assignments,
        "lanes": lanes,
        "recent_cycles": recent_cycles,
    });
    let mut status_val = status_val;
    let read_keys = match lane {
        SyncLane::ArmFast => vec![scopes_read_key(lane)],
        SyncLane::ArgDeep => vec![scopes_read_key(SyncLane::ArmFast), scopes_read_key(lane)],
    };
    for key in &read_keys {
        status_val[*key] = Value::Object(scopes_read.clone());
    }
    let kept_reads: Vec<String> = [SyncLane::ArmFast, SyncLane::ArgDeep]
        .map(scopes_read_key)
        .iter()
        .map(|key| {
            format!(
                "'{key}', COALESCE(state_kv.value->'{key}', '{{}}'::jsonb) \
                 || COALESCE(EXCLUDED.value->'{key}', '{{}}'::jsonb)"
            )
        })
        .collect();
    let kept_reads = kept_reads.join(", ");
    let status_lit = pg_quote_literal(&status_val.to_string());
    let _ = client
        .simple_query(&format!(
            "INSERT INTO state_kv (key, value, updated_at) VALUES ({kv_key_lit}, {status_lit}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET updated_at = NOW(), \
               value = EXCLUDED.value || jsonb_build_object({kept_reads})"
        ))
        .await;

    if let Some(first) = link_failures.first() {
        eprintln!(
            "[azure-inventory-observer] {} link writes failed; first: {first}",
            link_failures.len()
        );
        push_unique(
            &mut inventory_reason_codes,
            String::from("inventory_links_incomplete"),
        );
    }
    if deletes_failed > 0 {
        push_unique(
            &mut inventory_reason_codes,
            String::from("inventory_deletes_incomplete"),
        );
    }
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
    // The ARM listing has names only: no settings, relationships, or role assignments.
    if let Some(cause) = notes.fallback_from {
        push_unique(&mut inventory_reason_codes, cause.code());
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
        "deleted_count": deleted_ids.len(),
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
    for del_id in deleted_ids
        .iter()
        .take(MAX_INVENTORY_DELTA_IDS.saturating_sub(changed_resource_ids.len()))
    {
        changed_resource_ids.push(del_id.clone());
    }
    // The first reading of a scope, or of the properties of a resource, shows what was there already.
    let known = |rec: &ProjectedResource| {
        if in_observed_scope(&rec.neutral_id) {
            known_scopes.contains(rec.neutral_id.split('/').next().unwrap_or(""))
        } else {
            observed_scopes.is_subset(&known_scopes)
        }
    };
    let first_read = |rec: &ProjectedResource| {
        existing.get(&rec.neutral_id).is_some_and(|prev| !prev.has_properties)
            && properties_were_read(&rec.envelope_json)
    };
    // A setting that this version began to collect, or keeps in more detail, was there before too.
    let only_learned = |rec: &ProjectedResource| {
        existing
            .get(&rec.neutral_id)
            .and_then(|prev| prev.settings.as_ref())
            .is_some_and(|before| before.only_grew_to(&rec.envelope_json))
    };
    let change_ids: Vec<&String> = to_insert
        .iter()
        .filter(|rec| known(rec))
        .chain(to_update.iter().filter(|rec| !first_read(rec) && !only_learned(rec)))
        .map(|rec| &rec.neutral_id)
        .chain(&deleted_ids)
        .take(MAX_PERSISTED_CHANGE_NODES)
        .collect();
    if !change_ids.is_empty() {
        if let Ok(mut chg_client) = PgWireClient::checkout_pooled(&pg_cfg).await {
            for (idx, rid) in change_ids.into_iter().enumerate() {
                let chg_id = format!("change:inv:{next_seq}:{idx}:{}", &sha256_hex(rid.as_bytes())[..12]);
                let change = crate::change_nodes::ObservedChange {
                    id: &chg_id,
                    kind: "inventory.delta",
                    target_ref: rid,
                    actor_ref: "",
                    occurred_at: &now_iso,
                    evidence_ref: &run_rev,
                    details: json!({
                        "name": format!("Inventory delta cycle {next_seq}"),
                        "type": "inventory.delta",
                        "lane": lane.as_str(),
                        "effective_at": now_iso,
                        "source": OBSERVER_SOURCE_IDENTITY,
                    }),
                };
                let stored = match chg_client.simple_query(&change.node_sql(true)).await {
                    Ok(_) => chg_client.simple_query(&change.link_sql()).await,
                    Err(err) => Err(err),
                };
                if let Err(err) = stored {
                    eprintln!("[azure-inventory-observer] change node not stored: {err}");
                    break;
                }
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
        deleted_count: deleted_ids.len(),
        links_upserted_count,
        journal_entries_written,
        db_azure_resources_total,
        db_resource_groups_total,
        lanes,
        recent_cycles,
        changed_resource_ids,
        frozen_scopes: guard_decision.frozen_scopes,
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
