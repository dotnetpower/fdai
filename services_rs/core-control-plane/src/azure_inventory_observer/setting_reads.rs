// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Reads the settings the rules judge but Azure Resource Graph does not return with a resource:
//! diagnostic settings, blob protection, PostgreSQL TLS, SQL encryption and auditing, the age and the
//! end dates of Key Vault secrets, the backup of disks and machines, how privileged subscription roles are granted, what each assigned
//! role permits, and where Front Door sends its traffic. Resource Graph lists the definitions of custom roles only.
//!
//! Every read is a GET or a Resource Graph query that the `Reader` role allows. A key vault listing
//! goes through ARM, which returns secret attributes and never a secret value.
//!
//! A setting is stored only after Azure answered for it. A failed read leaves the setting out, so
//! its rule abstains instead of reporting compliance or a violation.

use super::*;
use futures_util::StreamExt as _;
use std::collections::HashSet;
use std::sync::Mutex;

/// Where the read settings live inside a stored resource's ARM `properties`. The keys below it are
/// the property names the policies read.
pub(crate) const OBSERVED_SETTINGS_KEY: &str = "fdaiObservedSettings";

/// A setting is read again after this long.
const REFRESH_AFTER: Duration = Duration::from_secs(60 * 60);
/// A failed read is tried again after this long.
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);
/// A setting that could not be read again is dropped after this long.
const DROP_AFTER: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_CONCURRENT_READS: usize = 8;
/// Bounds one cycle. What is left over is read in the next one.
const MAX_READS_PER_CYCLE: usize = 1_000;
const CYCLE_TIME_LIMIT: Duration = Duration::from_secs(45);
const MILLIS_PER_DAY: i64 = 86_400_000;
/// The next end dates of a vault that are kept. The number of the others is kept too.
const KEPT_ENDS: usize = 10;

const BACKUP_ITEMS_KQL: &str = concat!(
    "RecoveryServicesResources ",
    "| where type =~ 'microsoft.recoveryservices/vaults/backupfabrics/protectioncontainers/protecteditems' ",
    "or type =~ 'microsoft.dataprotection/backupvaults/backupinstances' ",
    "| project id, source = tolower(tostring(coalesce(properties.sourceResourceId, ",
    "properties.virtualMachineId, properties.dataSourceInfo.resourceID))), ",
    "state = tostring(coalesce(properties.protectionState, properties.currentProtectionState))"
);

const DISK_OWNERS_KQL: &str = concat!(
    "Resources | where type =~ 'microsoft.compute/disks' ",
    "| project id, managedBy = tolower(tostring(managedBy))"
);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum SettingRead {
    DiagnosticSettings,
    BlobProtection,
    PostgresTls,
    SqlEncryption,
    SqlAuditing,
    SecretAge,
    PrivilegedRoleGrants,
    RolePermissions,
    FrontDoorOrigins,
    /// Answered for all disks at once by two Resource Graph queries, never read for one disk.
    DiskBackup,
    /// Answered for all machines at once by the query of the disks.
    MachineBackup,
}

/// The settings that one read answers.
fn settings_of(read: SettingRead) -> &'static [&'static str] {
    match read {
        SettingRead::DiagnosticSettings => &["diagnostic_settings"],
        SettingRead::BlobProtection => {
            &["blob_soft_delete_enabled", "blob_soft_delete_days", "blob_versioning_enabled"]
        }
        SettingRead::PostgresTls => &["ssl_enforcement"],
        SettingRead::SqlEncryption => &["tde_enabled"],
        SettingRead::SqlAuditing => &["audit_enabled"],
        SettingRead::SecretAge => &["age_days", "expiry_next", "expiry_later_count", "expiry_never_count"],
        SettingRead::PrivilegedRoleGrants => &["role_assignments"],
        SettingRead::RolePermissions => {
            &["role_name", "role_actions", "role_not_actions", "role_data_actions", "role_not_data_actions"]
        }
        SettingRead::FrontDoorOrigins => &["origin_hosts"],
        SettingRead::DiskBackup => &["snapshot_policy_present"],
        SettingRead::MachineBackup => &["backup_enabled"],
    }
}

/// The settings to read for one Resource Graph row.
fn reads_for(row: &Value) -> Vec<SettingRead> {
    use SettingRead::*;
    let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or("");
    match text("type").to_ascii_lowercase().as_str() {
        "microsoft.storage/storageaccounts" => vec![DiagnosticSettings, BlobProtection],
        "microsoft.keyvault/vaults" => vec![DiagnosticSettings, SecretAge],
        "microsoft.containerservice/managedclusters" => vec![DiagnosticSettings],
        "microsoft.dbforpostgresql/flexibleservers" => vec![DiagnosticSettings, PostgresTls],
        // `master` is a system database: neither encryption nor a workspace is configured on it.
        "microsoft.sql/servers/databases"
            if !text("id").to_ascii_lowercase().ends_with("/databases/master") =>
        {
            vec![DiagnosticSettings, SqlEncryption, SqlAuditing]
        }
        "microsoft.resources/subscriptions" => vec![PrivilegedRoleGrants],
        "microsoft.authorization/roleassignments" => vec![RolePermissions],
        // Only Front Door Standard and Premium keep their origins in origin groups.
        "microsoft.cdn/profiles" if is_front_door(row) => vec![FrontDoorOrigins],
        "microsoft.compute/disks" => vec![DiskBackup],
        "microsoft.compute/virtualmachines" => vec![MachineBackup],
        _ => Vec::new(),
    }
}

fn is_front_door(row: &Value) -> bool {
    row.pointer("/sku/name")
        .and_then(Value::as_str)
        .is_some_and(|sku| sku.to_ascii_lowercase().ends_with("_azurefrontdoor"))
}

/// One query answers it for all resources at once.
fn is_backup(read: SettingRead) -> bool {
    matches!(read, SettingRead::DiskBackup | SettingRead::MachineBackup)
}

/// The resource a read asks Azure about. Assignments of one role share a single read.
fn target(row: &Value, read: SettingRead) -> Option<&str> {
    let id = match read {
        SettingRead::RolePermissions => row.pointer("/properties/roleDefinitionId"),
        _ => row.get("id"),
    };
    id.and_then(Value::as_str).filter(|id| id.starts_with('/'))
}

#[derive(Debug)]
struct CachedRead {
    /// The last answer from Azure and when it came.
    answer: Option<(Instant, Map)>,
    /// `None` for an answer that an earlier process stored.
    tried_at: Option<Instant>,
}

type Map = serde_json::Map<String, Value>;
type ReadKey = (String, SettingRead);
/// The stored settings by neutral resource id.
pub(super) type StoredSettings = HashMap<String, Map>;

/// The settings read so far, kept across cycles.
#[derive(Clone, Default)]
pub(super) struct SettingReadCache(Arc<Mutex<HashMap<ReadKey, CachedRead>>>);

/// The settings that the inventory holds. A new process starts from them: without them every setting
/// it has not read yet would disappear, be recorded as a change, and come back a cycle later.
pub(super) async fn stored_settings(cache: &SettingReadCache, dsn: Option<&str>) -> StoredSettings {
    if !cache.with(|entries| entries.is_empty()) {
        return StoredSettings::new();
    }
    let Some(Ok(cfg)) = dsn.map(PgConnectionConfig::from_dsn) else {
        return StoredSettings::new();
    };
    let sql = format!(
        "SELECT id, properties #>> '{{properties,properties,{OBSERVED_SETTINGS_KEY}}}' FROM ontology_resource \
         WHERE object_type = 'Resource' AND properties #> '{{properties,properties,{OBSERVED_SETTINGS_KEY}}}' IS NOT NULL"
    );
    let rows = PgWireClient::query_once(&cfg, &sql).await.map(|answer| answer.rows);
    rows.unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let mut cells = row.into_iter();
            let id = cells.next()??;
            Some((id, serde_json::from_str(&cells.next()??).ok()?))
        })
        .collect()
}

impl SettingReadCache {
    fn with<T>(&self, f: impl FnOnce(&mut HashMap<ReadKey, CachedRead>) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    fn is_due(&self, key: &ReadKey) -> bool {
        self.with(|entries| {
            entries.get(key).is_none_or(|entry| {
                let Some(tried_at) = entry.tried_at else { return true };
                let answered = entry.answer.as_ref().is_some_and(|(at, _)| *at == tried_at);
                tried_at.elapsed() >= if answered { REFRESH_AFTER } else { RETRY_AFTER }
            })
        })
    }

    /// The entries that hold a setting of `resources`. The rights of a role count for every role
    /// assignment, because they are stored by role and not by assignment.
    fn of<'a>(
        entries: &'a mut HashMap<ReadKey, CachedRead>,
        resources: &'a HashSet<String>,
    ) -> impl Iterator<Item = (&'a ReadKey, &'a mut CachedRead)> {
        let roles = resources.iter().any(|id| id.contains("roleassignments"));
        entries.iter_mut().filter(move |(key, _)| match key.1 {
            SettingRead::RolePermissions => roles,
            _ => resources.contains(&to_neutral_id(&key.0)),
        })
    }

    /// Makes the settings of `resources`, by neutral id, due. The known answers stay until then.
    pub(super) fn expire(&self, resources: &HashSet<String>) {
        self.with(|entries| Self::of(entries, resources).for_each(|(_, entry)| entry.tried_at = None));
    }

    /// Settings of `resources` that no cycle has asked Azure for since they became due.
    pub(super) fn not_tried(&self, resources: &HashSet<String>) -> usize {
        self.with(|entries| Self::of(entries, resources).filter(|(_, entry)| entry.tried_at.is_none()).count())
    }

    /// How many of `resources` have a setting without an answer from after `since`.
    pub(super) fn older_than(&self, resources: &HashSet<String>, since: Instant) -> usize {
        self.with(|entries| {
            // A disk of a node pool never has an answer, so only an old one counts for a disk.
            let older = |key: &ReadKey, entry: &CachedRead| match &entry.answer {
                Some((at, _)) => *at < since,
                None => !is_backup(key.1),
            };
            let ids: HashSet<&str> = Self::of(entries, resources)
                .filter(|(key, entry)| older(key, entry))
                .map(|(key, _)| key.0.as_str())
                .collect();
            ids.len()
        })
    }

    /// `changed` drops the answer from before the change when Azure gives no new one.
    fn record(&self, key: ReadKey, answer: Option<Map>, changed: bool) {
        let now = Instant::now();
        self.with(|entries| {
            let entry = entries.entry(key).or_insert(CachedRead {
                answer: None,
                tried_at: None,
            });
            entry.tried_at = Some(now);
            if let Some(settings) = answer {
                entry.answer = Some((now, settings));
            } else if changed {
                entry.answer = None;
            }
        });
    }

    /// Takes over what an earlier process stored for `key`, until Azure answers or it is too old.
    fn take_over(&self, key: &ReadKey, stored: &Map) {
        let settings: Map = settings_of(key.1)
            .iter()
            .filter_map(|name| Some((String::from(*name), stored.get(*name)?.clone())))
            .collect();
        if !settings.is_empty() {
            self.with(|entries| {
                entries
                    .entry(key.clone())
                    .or_insert(CachedRead { answer: Some((Instant::now(), settings)), tried_at: None });
            });
        }
    }

    fn settings(&self, key: &ReadKey) -> Option<Map> {
        self.with(|entries| {
            entries
                .get(key)?
                .answer
                .as_ref()
                .filter(|(at, _)| at.elapsed() < DROP_AFTER)
                .map(|(_, settings)| settings.clone())
        })
    }
}

struct Reader<'a> {
    arm_base: &'a str,
    token: &'a str,
    allow_loopback_test: bool,
}

impl Reader<'_> {
    async fn get(&self, path: &str, api_version: &str) -> Option<Value> {
        let url = format!("{}{path}?api-version={api_version}", self.arm_base);
        send_arm_json(Method::GET, &url, self.token, None).await.ok()
    }

    /// Every row of a listing, or nothing when a page is missing.
    async fn list(&self, path_and_query: &str) -> Option<Vec<Value>> {
        let url = format!("{}{path_and_query}", self.arm_base);
        list_arm_paginated(&url, self.token, self.allow_loopback_test)
            .await
            .ok()
            .filter(|page| page.complete)
            .map(|page| page.rows)
    }

    async fn read(&self, id: &str, row: &Value, read: SettingRead) -> Option<Map> {
        let settings = match read {
            SettingRead::DiagnosticSettings => diagnostic_settings(
                &self
                    .list(&format!(
                        "{id}{}/providers/Microsoft.Insights/diagnosticSettings?api-version=2021-05-01-preview",
                        log_source(row)
                    ))
                    .await?,
            ),
            SettingRead::BlobProtection => blob_protection(
                &self.get(&format!("{id}/blobServices/default"), "2023-05-01").await?,
                row.pointer("/properties/isHnsEnabled").and_then(Value::as_bool) == Some(true),
            )?,
            SettingRead::PostgresTls => postgres_tls(
                &self
                    .get(&format!("{id}/configurations/require_secure_transport"), "2022-12-01")
                    .await?,
            )?,
            SettingRead::SqlEncryption => {
                let answer = self
                    .get(&format!("{id}/transparentDataEncryption/current"), "2021-11-01")
                    .await?;
                json!({ "tde_enabled": state_is_enabled(&answer)? })
            }
            SettingRead::SqlAuditing => {
                // Auditing on the server covers each of its databases.
                let server = id.rsplit_once("/databases/")?.0;
                let mut enabled = false;
                for owner in [id, server] {
                    let answer = self
                        .get(&format!("{owner}/auditingSettings/default"), "2021-11-01")
                        .await?;
                    enabled |= state_is_enabled(&answer)?;
                }
                json!({ "audit_enabled": enabled })
            }
            SettingRead::SecretAge => secret_age(
                &self.list(&format!("{id}/secrets?api-version=2023-07-01")).await?,
                current_unix_ms(),
            )?,
            SettingRead::PrivilegedRoleGrants => role_grants(
                &self
                    .list(&format!(
                        "{id}/providers/Microsoft.Authorization/roleAssignmentScheduleInstances?api-version=2020-10-01&$filter=atScope()"
                    ))
                    .await?,
            )?,
            SettingRead::RolePermissions => role_permissions(&self.get(id, "2022-04-01").await?)?,
            SettingRead::FrontDoorOrigins => {
                const VERSION: &str = "api-version=2024-02-01";
                let mut origins = Vec::new();
                for group in self.list(&format!("{id}/originGroups?{VERSION}")).await? {
                    let name = group["name"].as_str()?;
                    // One unread group leaves the whole answer out: a part of it reads as complete.
                    origins.extend(
                        self.list(&format!("{id}/originGroups/{name}/origins?{VERSION}")).await?,
                    );
                }
                origin_hosts(&origins)
            }
            SettingRead::DiskBackup | SettingRead::MachineBackup => return None,
        };
        match settings {
            Value::Object(settings) => Some(settings),
            _ => None,
        }
    }
}

/// Where below the resource its logs are configured. A storage account itself only has metrics: its
/// logs belong to the blob service, or to the file service of an account that holds only files.
fn log_source(row: &Value) -> &'static str {
    let is = |key: &str, value: &str| {
        row.get(key).and_then(Value::as_str).is_some_and(|v| v.eq_ignore_ascii_case(value))
    };
    if !is("type", "microsoft.storage/storageaccounts") {
        ""
    } else if is("kind", "FileStorage") {
        "/fileServices/default"
    } else {
        "/blobServices/default"
    }
}

/// The settings that send at least one enabled log category to a workspace.
fn diagnostic_settings(rows: &[Value]) -> Value {
    let routed: Vec<Value> = rows
        .iter()
        .filter(|row| {
            row["properties"]["workspaceId"].as_str().is_some_and(|id| !id.trim().is_empty())
                && row["properties"]["logs"]
                    .as_array()
                    .is_some_and(|logs| logs.iter().any(|l| l["enabled"].as_bool() == Some(true)))
        })
        .map(|row| {
            let workspace = row["properties"]["workspaceId"].as_str().and_then(|id| id.rsplit('/').next());
            json!({ "name": row["name"].as_str().unwrap_or(""), "workspace": workspace.unwrap_or("").to_ascii_lowercase() })
        })
        .collect();
    json!({ "diagnostic_settings": routed })
}

/// Azure leaves a protection out of the answer while it was never turned on.
fn blob_protection(answer: &Value, hierarchical_namespace: bool) -> Option<Value> {
    let properties = answer.get("properties").filter(|p| p.is_object())?;
    let mut settings = json!({
        "blob_soft_delete_enabled":
            properties["deleteRetentionPolicy"]["enabled"].as_bool().unwrap_or(false),
    });
    if let Some(days) = properties["deleteRetentionPolicy"]["days"].as_i64() {
        settings["blob_soft_delete_days"] = json!(days);
    }
    // An account with a hierarchical namespace has no blob versioning to turn on.
    if !hierarchical_namespace {
        settings["blob_versioning_enabled"] =
            json!(properties["isVersioningEnabled"].as_bool().unwrap_or(false));
    }
    Some(settings)
}

fn postgres_tls(answer: &Value) -> Option<Value> {
    let enforced = match answer["properties"]["value"].as_str()?.to_ascii_lowercase().as_str() {
        "on" => "enabled",
        "off" => "disabled",
        _ => return None,
    };
    Some(json!({ "ssl_enforcement": enforced }))
}

fn state_is_enabled(answer: &Value) -> Option<bool> {
    answer["properties"]["state"].as_str().map(|state| state.eq_ignore_ascii_case("enabled"))
}

/// The age of the oldest enabled secret, counted from when its current version was created, and the next end
/// dates. The names stay in Azure: a question for them reads them there.
fn secret_age(rows: &[Value], now_ms: i64) -> Option<Value> {
    let mut oldest = 0;
    let (mut ends, mut without) = (Vec::new(), 0);
    for row in rows {
        let attributes = &row["properties"]["attributes"];
        if attributes["enabled"].as_bool() == Some(false) {
            continue;
        }
        let created_ms = attributes["created"].as_i64()?.checked_mul(1_000)?;
        oldest = oldest.max(now_ms.saturating_sub(created_ms) / MILLIS_PER_DAY);
        match attributes["exp"].as_i64().and_then(|end| end.checked_mul(1_000)) {
            Some(end) => ends.push(crate::mandatory_monitoring_observer::collectors::format_iso_utc(end).chars().take(10).collect::<String>()),
            None => without += 1,
        }
    }
    ends.sort();
    let later = ends.len().saturating_sub(KEPT_ENDS);
    ends.truncate(KEPT_ENDS);
    Some(json!({ "age_days": oldest, "expiry_next": ends, "expiry_later_count": later, "expiry_never_count": without }))
}

/// Roles that people and groups hold on the subscription itself. A role activated for a limited
/// time is not standing. Service principals are left out: just-in-time activation needs a person,
/// and a guest is a person. No name or address of a person is kept.
fn role_grants(rows: &[Value]) -> Option<Value> {
    let mut grants = Vec::new();
    for row in rows {
        let grant = &row["properties"];
        let holder = match grant["principalType"].as_str()? {
            "User" => {
                // Entra marks an account of another tenant in its sign-in name.
                match grant["expandedProperties"]["principal"]["userPrincipalName"].as_str() {
                    Some(name) if name.to_ascii_uppercase().contains("#EXT#") => "Guest",
                    Some(name) if !name.is_empty() => "User",
                    _ => "UnknownUser",
                }
            }
            "Group" | "ForeignGroup" => "Group",
            _ => continue,
        };
        let permanent = grant["endDateTime"].as_str().is_none_or(|end| end.trim().is_empty());
        grants.push(json!({
            "role_name": grant["expandedProperties"]["roleDefinition"]["displayName"].as_str()?,
            "principal_type": holder,
            "standing": grant["assignmentType"].as_str()? != "Activated" && permanent,
        }));
    }
    Some(json!({ "role_assignments": grants }))
}

/// The hosts of the origins that take traffic. Azure keeps a paused origin in the listing.
fn origin_hosts(origins: &[Value]) -> Value {
    let hosts: BTreeSet<String> = origins
        .iter()
        .map(|origin| &origin["properties"])
        .filter(|origin| !origin["enabledState"].as_str().is_some_and(|s| s.eq_ignore_ascii_case("disabled")))
        .filter_map(|origin| origin["hostName"].as_str())
        .map(|host| host.trim().to_ascii_lowercase())
        .filter(|host| !host.is_empty())
        .collect();
    json!({ "origin_hosts": hosts })
}

fn role_permissions(answer: &Value) -> Option<Value> {
    let role = &answer["properties"];
    let permissions = role["permissions"].as_array()?;
    let all = |key: &str| -> Vec<Value> {
        permissions
            .iter()
            .filter_map(|p| p[key].as_array())
            .flatten()
            .cloned()
            .collect()
    };
    Some(json!({
        "role_name": role["roleName"].as_str()?,
        "role_actions": all("actions"),
        "role_not_actions": all("notActions"),
        "role_data_actions": all("dataActions"),
        "role_not_data_actions": all("notDataActions"),
    }))
}

fn lower(row: &Value, key: &str) -> String {
    row[key].as_str().unwrap_or("").to_ascii_lowercase()
}

/// What a backup runs for, by lower-case id.
fn protected(backups: &[Value]) -> BTreeSet<String> {
    backups
        .iter()
        .filter(|item| {
            let state = lower(item, "state");
            !["stopped", "paused", "suspended", "error", "notprotected"]
                .iter()
                .any(|inactive| state.contains(inactive))
        })
        .map(|item| lower(item, "source"))
        .filter(|source| !source.is_empty())
        .collect()
}

/// Whether each disk has a backup, by lower-case disk id. A disk that belongs to a scale set
/// instance is left out: its instance is replaced, not restored.
fn disk_backup(protected: &BTreeSet<String>, disks: &[Value]) -> BTreeMap<String, bool> {
    disks
        .iter()
        .filter(|disk| !lower(disk, "managedBy").contains("/virtualmachinescalesets/"))
        .map(|disk| {
            let id = lower(disk, "id");
            let covered = protected.contains(&id) || protected.contains(&lower(disk, "managedBy"));
            (id, covered)
        })
        .collect()
}

fn store(row: &mut Value, settings: Map) {
    if settings.is_empty() {
        return;
    }
    let Some(row) = row.as_object_mut() else {
        return;
    };
    let properties = row.entry("properties").or_insert_with(|| json!({}));
    if !properties.is_object() {
        *properties = json!({});
    }
    let observed = &mut properties[OBSERVED_SETTINGS_KEY];
    if !observed.is_object() {
        *observed = json!({});
    }
    if let Some(observed) = observed.as_object_mut() {
        observed.extend(settings);
    }
}

fn arm_id(row: &Value) -> Option<&str> {
    row.get("id").and_then(Value::as_str).filter(|id| id.starts_with('/'))
}

/// The resources whose change, or whose undo, waits for a check of its effect.
pub(crate) async fn changed_resources(dsn: Option<&str>) -> std::collections::HashSet<String> {
    let Some(Ok(cfg)) = dsn.map(PgConnectionConfig::from_dsn) else {
        return Default::default();
    };
    let sql = "SELECT DISTINCT value->>'resource_ref' FROM agent_state \
               WHERE agent = 'Heimdall' AND key ~ '^(effect|undo):'";
    let rows = PgWireClient::query_once(&cfg, sql).await.map(|answer| answer.rows);
    rows.unwrap_or_default().into_iter().filter_map(|row| row.into_iter().next()?).collect()
}

/// Reads the settings that are due and adds everything known to `rows`. The settings of the
/// `changed` resources, by neutral id, are always due: somebody waits to see the new value.
pub(super) async fn add_observed_settings(
    cache: &SettingReadCache,
    arm_base: &str,
    token: &str,
    allow_loopback_test: bool,
    subscriptions: &[String],
    changed: &std::collections::HashSet<String>,
    stored: &StoredSettings,
    rows: &mut [Value],
) {
    let reader = Reader {
        arm_base,
        token,
        allow_loopback_test,
    };
    let known: Vec<(usize, ReadKey)> = rows
        .iter()
        .enumerate()
        .flat_map(|(index, row)| {
            reads_for(row)
                .into_iter()
                .filter_map(move |read| Some((index, (target(row, read)?.to_ascii_lowercase(), read))))
        })
        .collect();
    cache.with(|entries| {
        let current: std::collections::HashSet<&ReadKey> = known.iter().map(|(_, k)| k).collect();
        entries.retain(|key, _| current.contains(key));
    });
    if !stored.is_empty() {
        for (index, key) in &known {
            if let Some(settings) = arm_id(&rows[*index]).and_then(|id| stored.get(&to_neutral_id(id))) {
                cache.take_over(key, settings);
            }
        }
    }

    let is_changed = |key: &ReadKey| !changed.is_empty() && changed.contains(&to_neutral_id(&key.0));
    let all_returned = subscriptions.iter().all(|id| {
        rows.iter().any(|row| {
            row["type"].as_str().is_some_and(|kind| kind.eq_ignore_ascii_case("microsoft.resources/subscriptions"))
                && row["id"].as_str().and_then(|path| path.rsplit('/').next()).is_some_and(|one| one.eq_ignore_ascii_case(id))
        })
    });
    let shared: &[Value] = rows;
    let mut asked = std::collections::HashSet::new();
    let due: Vec<&(usize, ReadKey)> = known
        .iter()
        .filter(|(_, key)| !is_backup(key.1))
        .filter(|(_, key)| (is_changed(key) || cache.is_due(key)) && asked.insert(key))
        .take(MAX_READS_PER_CYCLE)
        .collect();
    let reads = futures_util::stream::iter(due)
    .for_each_concurrent(MAX_CONCURRENT_READS, |(index, key)| {
        let (reader, row, is_changed) = (&reader, &shared[*index], &is_changed);
        async move {
            if let Some(id) = target(row, key.1) {
                let answer = reader.read(id, row, key.1).await;
                cache.record(key.clone(), answer, is_changed(key));
            }
        }
    });
    let _ = tokio::time::timeout(CYCLE_TIME_LIMIT, reads).await;

    let of = |read: SettingRead| known.iter().map(|(_, key)| key).filter(move |key| key.1 == read).collect::<Vec<&ReadKey>>();
    let (disks, machines) = (of(SettingRead::DiskBackup), of(SettingRead::MachineBackup));
    // A failed query says nothing about the disks and machines, so what was known of them stays for a while.
    let backups = if disks.is_empty() && machines.is_empty() {
        None
    } else {
        query_arg_paginated(arm_base, token, subscriptions, BACKUP_ITEMS_KQL).await.ok().filter(|answer| answer.complete)
    };
    if let Some(backups) = backups {
        let protected = protected(&backups.rows);
        for key in machines {
            // Resource Graph leaves out a subscription that FDAI cannot read, and says nothing about it.
            let covered = protected.contains(&key.0);
            let answer = (covered || all_returned).then(|| Map::from_iter([(String::from("backup_enabled"), json!(covered))]));
            cache.record(key.clone(), answer, true);
        }
        let owners = if disks.is_empty() {
            None
        } else {
            query_arg_paginated(arm_base, token, subscriptions, DISK_OWNERS_KQL).await.ok().filter(|answer| answer.complete)
        };
        if let Some(owners) = owners {
            let backed_up = disk_backup(&protected, &owners.rows);
            for key in disks {
                let answer = backed_up.get(&key.0).map(|covered| {
                    Map::from_iter([(String::from("snapshot_policy_present"), json!(covered))])
                });
                cache.record(key.clone(), answer, true);
            }
        }
    }

    for (index, key) in &known {
        if let Some(settings) = cache.settings(key) {
            store(&mut rows[*index], settings);
        }
    }
}

#[cfg(test)]
#[path = "setting_reads_tests.rs"]
mod tests;
