// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part1_pantheonagent` split from `pantheon_control_loop`.

#[allow(unused_imports)]
use super::*;
use fdai_domain_core::inbound_rules::without_shut_rules;


pub const RULE_ACTIVATIONS_KV_KEY: &str = "operator-state:governance:rule-activations";
pub const PANTHEON_EVALUATOR_IDENTITY: &str = "fdai.pantheon.forseti.t0_opa";
pub(super) const SAGA_AUDIT_ADVISORY_LOCK_KEY: i64 = 7_301_948_102;
pub(super) const DEFAULT_SCAN_INTERVAL_SECS: u64 = 120;
pub(super) const MIN_SCAN_INTERVAL_SECS: u64 = 30;
pub(super) const MAX_SCAN_INTERVAL_SECS: u64 = 600;
pub(super) const MAX_STATE_KV_FINDINGS: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PantheonEnvelope {
    pub event_id: String,
    pub correlation_id: String,
    pub idempotency_key: String,
    pub topic: String,
    pub publisher: String,
    pub emitted_at: String,
    pub payload: Value,
}

impl PantheonEnvelope {
    /// The same event in the form that the event log stores.
    fn into_event(self) -> NewEvent {
        let resource = self.payload["resource_ref"].as_str().unwrap_or("").to_string();
        let event =
            NewEvent::new(&self.topic, self.correlation_id, self.idempotency_key, self.payload);
        if resource.is_empty() {
            event
        } else {
            event.ordered_by(resource)
        }
    }
}

#[derive(Debug, Clone)]
pub struct PantheonLoopConfig {
    pub enabled: bool,
    pub database_url: Option<String>,
    pub policies_dir: PathBuf,
    pub opa_bin: Option<PathBuf>,
    pub scan_interval_secs: u64,
}

impl PantheonLoopConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let enabled = fdai_contracts::runtime_settings::var("FDAI_PANTHEON_LOOP_ENABLED")
            .ok()
            .or_else(|| fdai_contracts::runtime_settings::var("FDAI_RULE_EVALUATOR_ENABLED").ok())
            .map(|v| {
                let low = v.trim().to_ascii_lowercase();
                !matches!(low.as_str(), "0" | "false" | "off" | "no" | "disabled")
            })
            .unwrap_or(true);

        let database_url = std::env::var("FDAI_DATABASE_URL")
            .ok()
            .or_else(|| std::env::var("FDAI_STATE_STORE_DSN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let policies_dir = std::env::var("FDAI_POLICIES_DIR")
            .ok()
            .map(PathBuf::from)
            .filter(|p| p.is_dir())
            .or_else(|| {
                let cwd = PathBuf::from("policies");
                if cwd.is_dir() {
                    Some(cwd)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| PathBuf::from("policies"));

        let opa_bin = resolve_opa_binary();

        let scan_interval_secs = fdai_contracts::runtime_settings::var("FDAI_PANTHEON_SCAN_INTERVAL_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_SCAN_INTERVAL_SECS)
            .clamp(MIN_SCAN_INTERVAL_SECS, MAX_SCAN_INTERVAL_SECS);

        Self {
            enabled,
            database_url,
            policies_dir,
            opa_bin,
            scan_interval_secs,
        }
    }
}

pub(super) fn resolve_opa_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("FDAI_OPA_BIN") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_opa = PathBuf::from(home).join(".local/bin/opa");
        if local_opa.is_file() {
            return Some(local_opa);
        }
    }
    for cand in ["/usr/local/bin/opa", "/usr/bin/opa"] {
        let p = PathBuf::from(cand);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct PantheonControlLoopSnapshot {
    pub enabled: bool,
    pub running: bool,
    pub execution_authority: bool,
    pub policy_engine: String,
    pub opa_available: bool,
    pub mode: String,
    pub scan_interval_secs: u64,
    pub last_cycle_at: Option<String>,
    pub last_duration_ms: Option<u64>,
    pub last_status: String,
    pub last_error: Option<String>,
    pub forseti_t0_evaluated_resources: usize,
    pub forseti_t0_violations: usize,
    pub forseti_t0_compliant: usize,
    pub forseti_t0_abstained: usize,
    pub total_cycles: u64,
}

#[derive(Clone)]
pub struct PantheonControlLoopState {
    pub(super) config: Arc<PantheonLoopConfig>,
    pub(super) runtime: Option<AgentRuntime>,
    pub(super) snapshot: Arc<RwLock<PantheonControlLoopSnapshot>>,
    pub(super) cycle_lock: Arc<tokio::sync::Mutex<()>>,
    /// The first discovery ends when the rules were checked against what it found.
    discovery: crate::azure_inventory_observer::DiscoveryProgress,
}

impl PantheonControlLoopState {
    #[must_use]
    pub fn from_env() -> Self {
        let cfg = PantheonLoopConfig::from_env();
        let opa_available = cfg.opa_bin.is_some() && cfg.policies_dir.is_dir();
        let snap = PantheonControlLoopSnapshot {
            enabled: cfg.enabled && cfg.database_url.is_some(),
            running: false,
            execution_authority: false,
            policy_engine: if opa_available {
                String::from("opa-rego:policies/**/*.rego")
            } else {
                String::from("opa-unavailable:fail-closed-abstain")
            },
            opa_available,
            mode: String::from("shadow"),
            scan_interval_secs: cfg.scan_interval_secs,
            last_status: String::from("pending"),
            ..PantheonControlLoopSnapshot::default()
        };
        let runtime = cfg.database_url.as_deref().and_then(|dsn| AgentRuntime::new(dsn).ok());
        Self {
            config: Arc::new(cfg),
            runtime,
            snapshot: Arc::new(RwLock::new(snap)),
            cycle_lock: Arc::new(tokio::sync::Mutex::new(())),
            discovery: crate::azure_inventory_observer::DiscoveryProgress::default(),
        }
    }

    /// Reports the rule checks of this process to the first discovery.
    #[must_use]
    pub fn with_discovery_progress(
        mut self,
        discovery: crate::azure_inventory_observer::DiscoveryProgress,
    ) -> Self {
        self.discovery = discovery;
        self
    }

    /// Where collectors and webhooks send their signals.
    #[must_use]
    pub fn signal_sink(&self) -> Option<SignalSink> {
        self.runtime.clone().map(SignalSink::Runtime)
    }

    #[must_use]
    pub fn agent_runtime(&self) -> Option<AgentRuntime> {
        self.runtime.clone()
    }

    /// Starts the 15 agents and the policy check that Forseti uses.
    pub fn spawn_pantheon_agents(&self) {
        let (true, Some(runtime)) = (self.config.enabled, self.runtime.as_ref()) else {
            return;
        };
        runtime.spawn();
        self.discovery.expect_rule_check();
        self.spawn_policy_check(runtime.clone());
        if let Some(dsn) = self.config.database_url.as_deref() {
            crate::operational_alert_dispatcher::spawn_finding_delivery_worker(dsn);
        }
    }

    /// Checks the resources that Forseti marked after a change, and all resources at an interval.
    fn spawn_policy_check(&self, runtime: AgentRuntime) {
        let state = self.clone();
        tokio::spawn(async move {
            let interval = Duration::from_secs(state.config.scan_interval_secs);
            let mut next_full = Instant::now() + Duration::from_secs(4);
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let marks = match runtime.changed_resources().await {
                    Ok(marks) => marks,
                    Err(error) => {
                        eprintln!("[pantheon:Forseti] changed resources unavailable: {error}");
                        continue;
                    }
                };
                let full = Instant::now() >= next_full
                    || state.discovery.rule_check_due()
                    || marks.iter().any(|mark| mark.resource_id == "*");
                if !full && marks.is_empty() {
                    continue;
                }
                let only = (!full)
                    .then(|| marks.iter().map(|mark| mark.resource_id.clone()).collect());
                if state.run_forseti_t0_pass(only).await.is_err() {
                    // The marks stay, so the next pass checks the same resources again.
                    tokio::time::sleep(Duration::from_secs(10)).await;
                    continue;
                }
                if full {
                    next_full = Instant::now() + interval;
                }
                if let Err(error) = runtime.clear_changed(&marks).await {
                    eprintln!("[pantheon:Forseti] checked resources stay marked: {error}");
                }
            }
        });
    }

    pub async fn trigger_reconcile_now(&self) -> PantheonControlLoopSnapshot {
        let _ = self.run_forseti_t0_pass(None).await;
        self.snapshot.read().await.clone()
    }

    pub(super) async fn run_forseti_t0_pass(
        &self,
        filter_ids: Option<BTreeSet<String>>,
    ) -> Result<(), String> {
        // Wait for a running pass. Returning early reported success for a pass that never ran.
        let _guard = self.cycle_lock.lock().await;
        {
            let mut s = self.snapshot.write().await;
            s.running = true;
        }

        let started = Instant::now();
        let now_iso = format_utc_rfc3339_now();
        let dsn = self
            .config
            .database_url
            .as_deref()
            .ok_or_else(|| String::from("database_url_unconfigured"))?;

        let full_pass = filter_ids.is_none();
        let covers_discovery = self.discovery.rule_check_started();
        let result = forseti_evaluate_with_opa(
            dsn,
            self.config.opa_bin.as_deref(),
            &self.config.policies_dir,
            filter_ids.as_ref(),
            &now_iso,
        )
        .await;

        let duration_ms = started.elapsed().as_millis() as u64;
        if covers_discovery {
            let checked = result.as_ref().ok().map(|report| report.resources_evaluated);
            self.discovery.rule_check_ended(checked);
        }
        match result {
            Ok(report) => {
                // Forseti judges the new findings from its own memory, which the finding
                // transaction wrote. Only a pass that found a change is worth an audit entry.
                let is_first_cycle = self.snapshot.read().await.total_cycles == 0;
                if is_first_cycle || report.newly_opened > 0 || report.newly_resolved > 0 {
                    let summary = NewEvent::new(
                        topic::VERDICT,
                        "policy-check",
                        format!("policy-check:{now_iso}"),
                        json!({
                            "kind": "cycle_summary",
                            "action_kind": "measurement.control_loop.v1",
                            "actor": "fdai.pantheon.forseti",
                            "owner_agent": "Forseti",
                            "tier": "t0",
                            "gate_route": if report.open_findings > 0 { "hil" } else { "compliant" },
                            "event_type": "pantheon.t0_rego_evaluation",
                            "resource_type": "governance.policy-bundle",
                            "resource_id": "policies/**/*.rego",
                            "target_resource_ref": "policies/**/*.rego",
                            "coverage": if full_pass { "all_resources" } else { "changed_resources" },
                            "resources_evaluated": report.resources_evaluated,
                            "open_findings": report.open_findings,
                            "newly_opened": report.newly_opened,
                            "newly_resolved": report.newly_resolved,
                            "compliant_checks": report.compliant_checks,
                            "abstained_checks": report.abstained_checks,
                            "duration_ms": duration_ms,
                            "policy_engine": "opa-rego",
                            "execution_authority": false,
                        }),
                    );
                    self.publish_as_forseti(vec![summary]).await;
                }

                eprintln!(
                    "[pantheon:Forseti] T0 OPA/Rego cycle ok: resources={} open={} (+{} -{}) compliant={} abstained={} ({}ms)",
                    report.resources_evaluated,
                    report.open_findings,
                    report.newly_opened,
                    report.newly_resolved,
                    report.compliant_checks,
                    report.abstained_checks,
                    duration_ms,
                );

                // Findings stay findings. Only impact or evidence of a compromise opens an incident.
                self.publish_incidents(dsn, &now_iso).await;

                let mut s = self.snapshot.write().await;
                s.running = false;
                s.last_cycle_at = Some(now_iso);
                s.last_duration_ms = Some(duration_ms);
                s.last_status = String::from("ok");
                s.last_error = None;
                // A pass over the changed resources knows nothing about the others.
                if full_pass {
                    s.forseti_t0_evaluated_resources = report.resources_evaluated;
                    s.forseti_t0_violations = report.open_findings;
                    s.forseti_t0_compliant = report.compliant_checks;
                    s.forseti_t0_abstained = report.abstained_checks;
                }
                s.total_cycles += 1;
                Ok(())
            }
            Err(err) => {
                eprintln!("[pantheon:Forseti] T0 OPA/Rego cycle error: {err}");
                // Incidents come from alerts, so a failed rule evaluation does not hold them up.
                self.publish_incidents(dsn, &now_iso).await;
                let mut s = self.snapshot.write().await;
                s.running = false;
                s.last_cycle_at = Some(now_iso);
                s.last_duration_ms = Some(duration_ms);
                s.last_status = String::from("abstained");
                s.last_error = Some(err.clone());
                s.total_cycles += 1;
                Err(err)
            }
        }
    }
}

impl PantheonControlLoopState {
    async fn publish_as_forseti(&self, events: Vec<NewEvent>) {
        let Some(runtime) = &self.runtime else { return };
        if let Err(error) = runtime.publish(AgentName::Forseti, &events).await {
            eprintln!("[pantheon:Forseti] events were not stored: {error}");
        }
    }

    /// Opens and ends incidents from the stored evidence. The next pass repeats what failed.
    async fn publish_incidents(&self, dsn: &str, now_iso: &str) {
        match canonical_incident_projection::build_incident_envelopes_from_db(dsn, now_iso)
            .await
        {
            Ok(envelopes) if envelopes.is_empty() => {}
            Ok(envelopes) => {
                let events = envelopes.into_iter().map(PantheonEnvelope::into_event).collect();
                self.publish_as_forseti(events).await;
            }
            Err(error) => eprintln!("[pantheon:Forseti] incidents not updated: {error}"),
        }
    }
}

pub fn build_pantheon_control_loop_routes(state: PantheonControlLoopState) -> Router {
    Router::new()
        .route("/internal/pantheon/control-loop/status", get(handle_pantheon_status))
        .route("/internal/pantheon/control-loop/run", post(handle_pantheon_run))
        .route("/internal/rules/evaluator/status", get(handle_pantheon_status))
        .route("/internal/rules/evaluator/run", post(handle_pantheon_run))
        .with_state(state)
}

pub(super) async fn handle_pantheon_status(State(state): State<PantheonControlLoopState>) -> fdai_http_runtime::axum::response::Response {
    let snap = state.snapshot.read().await.clone();
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        serde_json::to_value(&snap).unwrap_or_else(|_| json!({})),
    )
}

pub(super) async fn handle_pantheon_run(
    State(state): State<PantheonControlLoopState>,
    headers: fdai_http_runtime::axum::http::HeaderMap,
) -> fdai_http_runtime::axum::response::Response {
    if let Err(resp) =
        crate::effect_observation_gateway::require_internal_control_operator(&headers).await
    {
        return resp;
    }
    let snap = state.trigger_reconcile_now().await;
    fdai_http_runtime::json_no_store(
        StatusCode::OK,
        json!({ "ok": snap.last_error.is_none(), "snapshot": snap }),
    )
}

#[derive(Debug, Clone)]
pub(super) struct RuleMeta {
    pub(super) rule_id: String,
    pub(super) pkg_key: (String, String),
    pub(super) severity: String,
    pub(super) category: String,
    pub(super) title: String,
    pub(super) remediates: String,
    /// What the rule sets for its policy, such as a required tag name or a minimum retention.
    pub(super) parameters: Value,
    pub(super) action_parameters: Value,
    pub(super) enabled: bool,
}

#[derive(Debug, Clone)]
pub(super) struct ProjectedRegoInput {
    pub(super) resource_ref: String,
    pub(super) resource_name: String,
    pub(super) resource_type: String,
    pub(super) rego_input: Value,
    pub(super) observed_props: BTreeSet<String>,
    /// How long the blob service keeps deleted blobs.
    pub(super) blob_retention_days: Option<i64>,
    /// Why a rule fails, where its policy cannot tell.
    pub(super) reasons: BTreeMap<String, &'static str>,
    /// Rules that ask nothing of this resource. Their open findings close.
    pub(super) not_applicable: BTreeSet<&'static str>,
}

pub(super) struct ForsetiEvalReport {
    pub(super) resources_evaluated: usize,
    pub(super) open_findings: usize,
    pub(super) newly_opened: usize,
    pub(super) newly_resolved: usize,
    pub(super) compliant_checks: usize,
    pub(super) abstained_checks: usize,
}

/// Maps `policies/<dir>/<file>.rego` reference to `(dir, file_stem)` matching `data.fdai.<dir>.<stem>`.
pub(super) fn policy_ref_to_package_key(reference: &str) -> Option<(String, String)> {
    let trimmed = reference.trim().trim_start_matches("policies/");
    let (dir, file) = trimmed.split_once('/')?;
    let stem = file.strip_suffix(".rego")?;
    if dir.is_empty() || stem.is_empty() {
        return None;
    }
    Some((dir.to_string(), stem.to_string()))
}

/// Required observed property keys per Rego rule so Forseti abstains honestly when an ARM
/// property was not projected (prevents `!= true` false positives on unmeasured fields).
pub(super) fn required_observed_prop_for_rule(rule_id: &str) -> Option<&'static str> {
    match rule_id {
        "compute.vm.environment-tag.required"
        | "resource-group.environment-tag.required"
        | "resource-group.owner-tag.required"
        | "resource-group.cost-center-tag.required"
        | "object-storage.owner-tag.required"
        | "object-storage.cost-center-tag.required" => Some("tags"),
        "compute.vm.managed-identity.assigned" => Some("identity_type"),
        "object-storage.https-only.required" => Some("enable_https_traffic_only"),
        "object-storage.public-access.deny" => Some("public_access"),
        "object-storage.shared-key-access.disabled" => Some("allow_shared_key_access"),
        "object-storage.min-tls-version" => Some("min_tls_version"),
        "object-storage.private-endpoint.required" => Some("public_network_access_enabled"),
        "object-storage.encryption-at-rest.required" => Some("infrastructure_encryption_enabled"),
        "object-storage.soft-delete-blob" => Some("blob_soft_delete_enabled"),
        "object-storage.versioning-enabled" => Some("blob_versioning_enabled"),
        "secret-store.public-network-access.disabled" => Some("public_network_access_enabled"),
        "secret-store.purge-protection.enabled" => Some("purge_protection_enabled"),
        "secret-store.rbac-authorization.enabled" => Some("rbac_authorization_enabled"),
        "secret-store.soft-delete.enabled" => Some("soft_delete_enabled"),
        "secret-store.rotation-overdue" => Some("age_days"),
        "kubernetes-cluster.rbac-enabled" => Some("azure_rbac_enabled"),
        "kubernetes-cluster.private-cluster" => Some("private_cluster_enabled"),
        "kubernetes-cluster.network-policy" => Some("network_policy"),
        "kubernetes-node-pool.multi-zone" => Some("availability_zones"),
        "compute.vm-scale-set.zone-redundancy" | "cache.zone-redundant" => Some("zones"),
        "network.nsg.no-internet-inbound-rdp" | "network.nsg.no-internet-inbound-ssh" => {
            Some("inbound_security_rules")
        }
        "network.nsg.no-inbound-any-rdp" | "network.nsg.no-inbound-any-ssh" => Some("security_rules"),
        "network.vnet.ddos-plan.required" => Some("ddos_protection_plan_id"),
        "postgresql-server.high-availability" => Some("ha_mode"),
        "postgresql-server.ssl-enforcement" => Some("ssl_enforcement"),
        "postgresql-server.encryption-at-rest" => Some("encryption_at_rest_enabled"),
        "postgresql-server.point-in-time-restore" => Some("backup_retention_days"),
        "sql-database.tde-required" => Some("tde_enabled"),
        "sql-database.audit-enabled" => Some("audit_enabled"),
        "sql-database.zone-redundant" => Some("zone_redundant"),
        "sql-database.geo-redundant-backup" => Some("geo_redundant_backup_enabled"),
        "disk.snapshot-policy.required" => Some("snapshot_policy_present"),
        r if r.ends_with(".diagnostic-settings-required") => Some("diagnostic_settings"),
        "managed-identity.role-assignment.no-wildcard-action" => Some("role_assignment_actions"),
        "subscription.role-assignment.no-guest-privileged" => Some("guest_role_assignments"),
        r if r.contains("role-assignment") => Some("role_assignments"),
        _ => fdai_agents::rule::uncollected_input(rule_id),
    }
}

/// Every NSG rule field the policies read, with the name they read it by.
const NSG_RULE_FIELDS: &[(&str, &str)] = &[
    ("protocol", "protocol"),
    ("priority", "priority"),
    ("source_address_prefix", "sourceAddressPrefix"),
    ("source_address_prefixes", "sourceAddressPrefixes"),
    ("source_port_range", "sourcePortRange"),
    ("source_port_ranges", "sourcePortRanges"),
    ("destination_address_prefix", "destinationAddressPrefix"),
    ("destination_address_prefixes", "destinationAddressPrefixes"),
    ("destination_port_range", "destinationPortRange"),
    ("destination_port_ranges", "destinationPortRanges"),
    (
        "destination_application_security_groups",
        "destinationApplicationSecurityGroups",
    ),
];

/// Renames one ARM security rule for the policies. A field ARM left out, or sent as an empty
/// list, stays absent: the policies test some of these fields only for presence.
fn project_nsg_rule(rule: &Value) -> Value {
    let arm = rule.get("properties").unwrap_or(rule);
    let text = |key: &str| arm.get(key).and_then(Value::as_str).unwrap_or("");
    let mut out = Map::new();
    out.insert(String::from("direction"), json!(text("direction")));
    out.insert(String::from("access"), json!(text("access")));
    for (policy_name, arm_name) in NSG_RULE_FIELDS {
        if let Some(value) = arm.get(*arm_name).filter(|v| {
            !v.is_null() && !v.as_array().is_some_and(Vec::is_empty)
        }) {
            out.insert(String::from(*policy_name), value.clone());
        }
    }
    Value::Object(out)
}

/// Projects backup, encryption, DDoS, and availability zone settings. Where ARM leaves a setting
/// out to mean "not configured", the absence counts only when the collected record holds the
/// other ARM properties, so a record cut to its size limit still abstains.
fn project_backup_encryption_and_zones(
    rt: &str,
    inner: &Value,
    arm: &Value,
    props: &mut Map<String, Value>,
    observed: &mut BTreeSet<String>,
) {
    let mut observe = |key: &str, value: Option<Value>| {
        if let Some(value) = value {
            props.insert(String::from(key), value);
            observed.insert(String::from(key));
        }
    };
    let collected = arm.as_object().is_some_and(|m| !m.is_empty());
    match rt {
        "object-storage" => {
            // Azure accepts shared keys until the account turns them off.
            if collected && arm.get("allowSharedKeyAccess").is_none_or(Value::is_null) {
                observe("allow_shared_key_access", Some(json!(true)));
            }
            observe(
                "infrastructure_encryption_enabled",
                arm.get("encryption").filter(|e| e.is_object()).map(|e| {
                    json!(e["requireInfrastructureEncryption"].as_bool().unwrap_or(false))
                }),
            );
        }
        "network.vnet" => observe(
            "ddos_protection_plan_id",
            collected.then(|| {
                json!(arm
                    .pointer("/ddosProtectionPlan/id")
                    .and_then(Value::as_str)
                    .unwrap_or(""))
            }),
        ),
        "postgresql-server" => {
            observe(
                "backup_retention_days",
                arm.pointer("/backup/backupRetentionDays")
                    .filter(|v| v.is_number())
                    .cloned(),
            );
            // Flexible servers always encrypt storage; ARM reports with whose key.
            observe(
                "encryption_at_rest_enabled",
                arm.pointer("/dataEncryption/type")
                    .and_then(Value::as_str)
                    .map(|v| json!(!v.is_empty())),
            );
        }
        "sql-database" => {
            observe(
                "zone_redundant",
                arm.get("zoneRedundant").filter(|v| v.is_boolean()).cloned(),
            );
            observe(
                "geo_redundant_backup_enabled",
                // Azure moves the backups within 48 hours after a change. Until then `current` still
                // names the earlier place, and a correct change would look as if it had no effect.
                arm.get("requestedBackupStorageRedundancy")
                    .filter(|v| v.is_string())
                    .or_else(|| arm.get("currentBackupStorageRedundancy"))
                    .and_then(Value::as_str)
                    .map(|v| json!(v.to_ascii_lowercase().starts_with("geo"))),
            );
        }
        "kubernetes-node-pool" => observe(
            "availability_zones",
            arm.get("availabilityZones")
                .filter(|v| v.is_array())
                .cloned()
                .or_else(|| collected.then(|| json!([]))),
        ),
        "compute.vm-scale-set" | "cache" => {
            observe("zones", inner.get("zones").filter(|v| v.is_array()).cloned());
        }
        _ => {}
    }
}

/// Projects the settings the inventory read apart from the resource. A setting Azure did not answer
/// for is absent here, so its rule abstains.
fn project_observed_settings(
    rt: &str,
    arm: &Value,
    props: &mut Map<String, Value>,
    observed: &mut BTreeSet<String>,
) {
    let keys: &[&str] = match rt {
        "object-storage" => &[
            "diagnostic_settings",
            "blob_soft_delete_enabled",
            "blob_versioning_enabled",
        ],
        "secret-store" => &["diagnostic_settings", "age_days"],
        "kubernetes-cluster" => &["diagnostic_settings"],
        "postgresql-server" => &["diagnostic_settings", "ssl_enforcement"],
        "sql-database" => &["diagnostic_settings", "tde_enabled", "audit_enabled"],
        "disk" => &["snapshot_policy_present"],
        "subscription" => &["role_assignments"],
        _ => return,
    };
    let settings = &arm[crate::azure_inventory_observer::setting_reads::OBSERVED_SETTINGS_KEY];
    for key in keys {
        if let Some(value) = settings.get(*key).filter(|v| !v.is_null()) {
            props.insert(String::from(*key), value.clone());
            observed.insert(String::from(*key));
        }
    }
    // A group can hold guests that this inventory does not list, so it hides the answer unless a
    // guest is already known.
    if let Some(grants) = settings["role_assignments"].as_array().filter(|_| rt == "subscription") {
        let privileged = |grant: &&Value| {
            matches!(
                grant["role_name"].as_str(),
                Some(
                    "Owner"
                        | "Contributor"
                        | "User Access Administrator"
                        | "Role Based Access Control Administrator"
                )
            )
        };
        let mut holders = grants
            .iter()
            .filter(privileged)
            .map(|grant| grant["principal_type"].as_str().unwrap_or(""));
        if holders.clone().any(|h| h == "Guest") || holders.all(|h| h == "User") {
            observed.insert(String::from("guest_role_assignments"));
        }
    }
}

/// Projects an `ontology_resource` JSON envelope into canonical Rego `input.resource`
/// and returns the exact set of genuinely observed property keys.
pub(super) fn project_resource_for_rego(id: &str, envelope: &Value) -> Option<ProjectedRegoInput> {
    let rt = envelope
        .get("type")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())?;
    let name = envelope
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(id)
        .to_string();
    let inner = envelope.get("properties").unwrap_or(&Value::Null);
    let arm = inner.get("properties").unwrap_or(&Value::Null);

    let mut props = Map::new();
    let mut observed = BTreeSet::new();

    // An absent tag map means the resource has no tags, unless the record was cut to its size limit.
    // Azure compares tag names without case, and the rules name them in lower case.
    let tags = inner.get("tags").and_then(Value::as_object).map(|tags| {
        tags.iter().map(|(name, value)| (name.to_ascii_lowercase(), value.clone())).collect::<Map<_, _>>()
    });
    if tags.is_some() || inner.get("_truncated").is_none() {
        observed.insert(String::from("tags"));
    }
    props.insert(String::from("tags"), Value::Object(tags.unwrap_or_default()));

    // Identity type on VMs
    if rt == "compute.vm" {
        let id_type = inner
            .get("identity_type")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("None");
        props.insert(String::from("identity_type"), Value::String(id_type.to_string()));
        observed.insert(String::from("identity_type"));
    }

    // Object Storage ARM properties
    if let Some(b) = arm.get("supportsHttpsTrafficOnly").and_then(Value::as_bool) {
        props.insert(String::from("enable_https_traffic_only"), Value::Bool(b));
        observed.insert(String::from("enable_https_traffic_only"));
    }
    if let Some(b) = arm.get("allowBlobPublicAccess").and_then(Value::as_bool) {
        props.insert(
            String::from("public_access"),
            Value::String(if b { "enabled" } else { "disabled" }.to_string()),
        );
        observed.insert(String::from("public_access"));
    }
    if let Some(b) = arm.get("allowSharedKeyAccess").and_then(Value::as_bool) {
        props.insert(String::from("allow_shared_key_access"), Value::Bool(b));
        observed.insert(String::from("allow_shared_key_access"));
    }
    if let Some(v) = arm.get("minimumTlsVersion").and_then(Value::as_str) {
        props.insert(String::from("min_tls_version"), Value::String(v.to_string()));
        observed.insert(String::from("min_tls_version"));
    }
    if let Some(v) = arm.get("publicNetworkAccess").and_then(Value::as_str) {
        let enabled = v.eq_ignore_ascii_case("Enabled");
        props.insert(String::from("public_network_access_enabled"), Value::Bool(enabled));
        observed.insert(String::from("public_network_access_enabled"));
    }
    if let Some(arr) = arm.get("privateEndpointConnections").and_then(Value::as_array) {
        props.insert(String::from("private_endpoints"), Value::Array(arr.clone()));
        observed.insert(String::from("private_endpoints"));
    }

    // Secret Store (Key Vault) ARM properties
    if let Some(b) = arm.get("enablePurgeProtection").and_then(Value::as_bool) {
        props.insert(String::from("purge_protection_enabled"), Value::Bool(b));
        observed.insert(String::from("purge_protection_enabled"));
    } else if rt == "secret-store"
        && arm
            .as_object()
            .is_some_and(|m| m.contains_key("vaultUri") || m.contains_key("enableSoftDelete"))
    {
        props.insert(String::from("purge_protection_enabled"), Value::Bool(false));
        observed.insert(String::from("purge_protection_enabled"));
    }
    if let Some(b) = arm.get("enableRbacAuthorization").and_then(Value::as_bool) {
        props.insert(String::from("rbac_authorization_enabled"), Value::Bool(b));
        observed.insert(String::from("rbac_authorization_enabled"));
    }
    if let Some(b) = arm.get("enableSoftDelete").and_then(Value::as_bool) {
        props.insert(String::from("soft_delete_enabled"), Value::Bool(b));
        observed.insert(String::from("soft_delete_enabled"));
    }

    // Kubernetes Cluster (AKS) ARM properties
    // `enableRBAC` is the RBAC of Kubernetes itself. Azure leaves the profile out of a cluster
    // without Microsoft Entra integration, which cannot use Azure RBAC.
    if rt == "kubernetes-cluster" && arm.as_object().is_some_and(|m| !m.is_empty()) {
        let on = arm.pointer("/aadProfile/enableAzureRBAC").and_then(Value::as_bool).unwrap_or(false);
        props.insert(String::from("azure_rbac_enabled"), Value::Bool(on));
        observed.insert(String::from("azure_rbac_enabled"));
    }
    if let Some(b) = arm
        .get("apiServerAccessProfile")
        .and_then(|p| p.get("enablePrivateCluster"))
        .and_then(Value::as_bool)
    {
        props.insert(String::from("private_cluster_enabled"), Value::Bool(b));
        observed.insert(String::from("private_cluster_enabled"));
    } else if rt == "kubernetes-cluster"
        && arm
            .as_object()
            .is_some_and(|m| m.contains_key("fqdn") || m.contains_key("kubernetesVersion"))
    {
        props.insert(String::from("private_cluster_enabled"), Value::Bool(false));
        observed.insert(String::from("private_cluster_enabled"));
    }
    if let Some(net_prof) = arm.get("networkProfile").and_then(Value::as_object) {
        let engine = net_prof.get("networkPolicy").and_then(Value::as_str);
        if let Some(np) = engine.filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none")) {
            props.insert(String::from("network_policy"), Value::String(np.to_string()));
        }
        observed.insert(String::from("network_policy"));
    }

    // PostgreSQL Server ARM properties
    if let Some(m) = arm
        .get("highAvailability")
        .and_then(|v| v.get("mode"))
        .and_then(Value::as_str)
    {
        props.insert(String::from("ha_mode"), Value::String(m.to_string()));
        observed.insert(String::from("ha_mode"));
    }
    if let Some(v) = arm.get("sslEnforcement").and_then(Value::as_str) {
        props.insert(
            String::from("ssl_enforcement"),
            Value::String(v.to_ascii_lowercase()),
        );
        observed.insert(String::from("ssl_enforcement"));
    }

    project_backup_encryption_and_zones(&rt, inner, arm, &mut props, &mut observed);
    project_observed_settings(&rt, arm, &mut props, &mut observed);

    // Network NSG security rules
    if let Some(rules) = arm.get("securityRules").filter(|rules| rules.is_array()) {
        // An allow rule that earlier rules keep from opening anything must not look like an open port.
        let all: Vec<Value> = without_shut_rules(rules).into_iter().map(project_nsg_rule).collect();
        let inbound: Vec<Value> = all
            .iter()
            .filter(|r| r["direction"].as_str().is_some_and(|d| d.eq_ignore_ascii_case("Inbound")))
            .cloned()
            .collect();
        props.insert(String::from("security_rules"), Value::Array(all));
        props.insert(String::from("inbound_security_rules"), Value::Array(inbound));
        observed.insert(String::from("security_rules"));
        observed.insert(String::from("inbound_security_rules"));
    }

    // Observed Diagnostic Settings (only projected when explicitly observed, never fabricated).
    if let Some(diag) = inner
        .get("diagnostic_settings")
        .or_else(|| arm.get("diagnosticSettings"))
        .filter(|v| v.is_array())
    {
        props.insert(String::from("diagnostic_settings"), diag.clone());
        observed.insert(String::from("diagnostic_settings"));
    }

    let rego_input = json!({
        "resource": {
            "id": id,
            "name": name,
            "type": rt,
            "props": Value::Object(props),
        }
    });

    Some(ProjectedRegoInput {
        resource_ref: id.to_string(),
        resource_name: name,
        resource_type: rt,
        rego_input,
        observed_props: observed,
        blob_retention_days: arm
            .pointer(&format!(
                "/{}/blob_soft_delete_days",
                crate::azure_inventory_observer::setting_reads::OBSERVED_SETTINGS_KEY
            ))
            .and_then(Value::as_i64),
        reasons: BTreeMap::new(),
        not_applicable: BTreeSet::new(),
    })
}

/// Azure creates and manages the `master` database of each SQL server, so nobody can configure it.
pub(super) fn rules_apply(resource_ref: &str) -> bool {
    !(resource_ref.ends_with("/databases/master") && resource_ref.contains("/microsoft.sql/"))
}

impl ProjectedRegoInput {
    /// Gives the policy of `rule` its parameters. Other policies of the same resource can use the
    /// same names, so each policy sees only its own.
    pub(super) fn tune(&mut self, rule: &RuleMeta) {
        if rule.parameters.as_object().is_some_and(|p| !p.is_empty()) {
            self.rego_input["tuned"][&rule.pkg_key.0][&rule.pkg_key.1] = rule.parameters.clone();
        }
        // The policy only asks whether blobs can be restored. Fewer days than the rule wants do not
        // give the protection that it asks for.
        let wanted = rule.parameters["retention_days"].as_i64();
        let enabled = &mut self.rego_input["resource"]["props"]["blob_soft_delete_enabled"];
        if let (true, Some(days), Some(wanted)) = (*enabled == true, self.blob_retention_days, wanted) {
            if days < wanted {
                *enabled = json!(false);
                self.reasons.insert(rule.rule_id.clone(), "blob_soft_delete_retention_too_short");
            }
        }
    }
}

/// Evaluates a batch of resources against `policies/**/*.rego` in a single OPA process call.
pub(super) async fn run_opa_batch_eval(
    opa_bin: &Path,
    policies_dir: &Path,
    items: &[ProjectedRegoInput],
) -> Result<Vec<Value>, String> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let batch_input = Value::Array(items.iter().map(|it| it.rego_input.clone()).collect());
    let input_bytes = serde_json::to_vec(&batch_input)
        .map_err(|e| format!("opa batch serialize failed: {e}"))?;

    // Single OPA evaluation of all items using Rego comprehension over `input[i]`:
    // evaluates all 52 policies against every resource in one subprocess invocation!
    // A policy whose rule sets parameters is evaluated once more with them, and that result wins.
    let query = "[r | some i; inp := input[i]; base := data.fdai with input as inp; \
        tuned := {folder: {policy: result | some policy; parameters := policies[policy]; \
            result := data.fdai[folder][policy] with input as object.union(inp, {\"parameters\": parameters})} | \
          some folder; policies := object.get(inp, \"tuned\", {})[folder]}; \
        r := object.union(base, tuned)]";
    let mut child = Command::new(opa_bin)
        .arg("eval")
        .arg("-d")
        .arg(policies_dir)
        .arg("-I")
        .arg("-f")
        .arg("json")
        .arg(query)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to spawn opa: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&input_bytes)
            .await
            .map_err(|e| format!("failed writing opa stdin: {e}"))?;
        drop(stdin);
    }

    let output = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
        .await
        .map_err(|_| String::from("opa eval timed out (30s)"))?
        .map_err(|e| format!("opa wait failed: {e}"))?;

    if !output.status.success() {
        // With JSON output, OPA reports the errors of a query on the standard output.
        let errors = [output.stderr, output.stdout].concat();
        let preview: String = String::from_utf8_lossy(&errors).split_whitespace().collect::<Vec<_>>().join(" ").chars().take(280).collect();
        return Err(format!("opa eval failed ({}): {preview}", output.status));
    }

    let parsed: Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("opa json parse failed: {e}"))?;
    let arr = parsed
        .get("result")
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .and_then(|r| r.get("expressions"))
        .and_then(Value::as_array)
        .and_then(|e| e.first())
        .and_then(|e| e.get("value"))
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| String::from("unexpected opa output envelope"))?;
    Ok(arr)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RawRegoRuleRow {
    pub(super) id: String,
    pub(super) resource_type: String,
    pub(super) severity: String,
    pub(super) category: String,
    pub(super) title: String,
    pub(super) origin: String,
    pub(super) remediates: String,
    /// What the rule sets for its policy, such as a required tag name or a minimum retention.
    pub(super) parameters: Value,
    pub(super) action_parameters: Value,
    pub(super) pkg_key: (String, String),
}

#[derive(Clone, Debug)]
pub(super) struct CachedRegoCatalog {
    pub(super) version_key: String,
    pub(super) rows: Arc<Vec<RawRegoRuleRow>>,
}

pub(super) static REGO_RULE_CATALOG_CACHE: OnceLock<Mutex<Option<CachedRegoCatalog>>> = OnceLock::new();
pub(super) static REGO_RULE_CATALOG_REFRESH_LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();

pub(super) fn parse_rego_rules_from_rules_json(raw_rules_json: &str) -> Vec<RawRegoRuleRow> {
    let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(raw_rules_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for r in arr {
        let kind = r
            .pointer("/check_logic/kind")
            .and_then(Value::as_str)
            .unwrap_or("");
        if kind != "rego" {
            continue;
        }
        let id = r.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let rt = r
            .get("resource_type")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let sev = r
            .get("severity")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("medium");
        let cat = r
            .get("category")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("security");
        let title = r
            .get("title_ko")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                r.get("title")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or(id);
        let origin = r.get("origin").and_then(Value::as_str).unwrap_or("").trim();
        let policy_ref = r
            .pointer("/check_logic/reference")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let Some(pkg_key) = policy_ref_to_package_key(policy_ref) else {
            continue;
        };
        if id.is_empty() || rt.is_empty() {
            continue;
        }
        out.push(RawRegoRuleRow {
            id: id.to_string(),
            resource_type: rt,
            severity: sev.to_string(),
            category: cat.to_string(),
            title: title.to_string(),
            origin: origin.to_string(),
            remediates: r["remediates"].as_str().unwrap_or("").trim().to_string(),
            parameters: r["parameters"].clone(),
            action_parameters: r["action_parameters"].clone(),
            pkg_key,
        });
        if out.len() >= 300 {
            break;
        }
    }
    out
}

pub(super) async fn load_rego_rules_cached(client: &mut PgWireClient) -> Result<Arc<Vec<RawRegoRuleRow>>, String> {
    // Heap-only tuple version probe (no TOAST read, zero PostgreSQL temp spill).
    let version_sql = "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text \
                       FROM state_kv \
                       WHERE key = 'operator-projection:workflow:rule.list' \
                       LIMIT 1";
    let vres = client
        .simple_query(version_sql)
        .await
        .map_err(|e| format!("probe rego rules version failed: {e}"))?;
    let Some(vrow) = vres.rows.first() else {
        return Ok(Arc::new(Vec::new()));
    };
    let version_key = format!(
        "{}|{}|{}",
        vrow.first().and_then(|v| v.as_deref()).unwrap_or(""),
        vrow.get(1).and_then(|v| v.as_deref()).unwrap_or(""),
        vrow.get(2).and_then(|v| v.as_deref()).unwrap_or("")
    );

    let cache = REGO_RULE_CATALOG_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(&cached.rows));
            }
        }
    }

    let refresh_lock = REGO_RULE_CATALOG_REFRESH_LOCK.get_or_init(|| tokio::sync::Mutex::new(()));
    let _refresh_guard = refresh_lock.lock().await;
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ref cached) = *guard {
            if cached.version_key == version_key {
                return Ok(Arc::clone(&cached.rows));
            }
        }
    }

    // Single-row fetch avoids jsonb_array_elements SRF temp-file spill on the 26MB state_kv row.
    let fetch_sql = "SELECT current_database()::text, COALESCE(updated_at::text, ''), xmin::text, \
                            COALESCE((value->'rules')::text, '[]') \
                     FROM state_kv \
                     WHERE key = 'operator-projection:workflow:rule.list' \
                     LIMIT 1";
    let fres = client
        .simple_query(fetch_sql)
        .await
        .map_err(|e| format!("load rego rules failed: {e}"))?;
    let Some(frow) = fres.rows.first() else {
        return Ok(Arc::new(Vec::new()));
    };
    let loaded_ver = format!(
        "{}|{}|{}",
        frow.first().and_then(|v| v.as_deref()).unwrap_or(""),
        frow.get(1).and_then(|v| v.as_deref()).unwrap_or(""),
        frow.get(2).and_then(|v| v.as_deref()).unwrap_or("")
    );
    let raw_rules = frow.get(3).and_then(|v| v.as_deref()).unwrap_or("[]");
    let rows = Arc::new(parse_rego_rules_from_rules_json(raw_rules));
    {
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some(CachedRegoCatalog {
            version_key: loaded_ver,
            rows: Arc::clone(&rows),
        });
    }
    Ok(rows)
}
