// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP Submodule `azure_inventory_observer::delta_changes`:
//! Consumes Azure Resource Graph `resourcechanges` delta rows (`change_window::resource_changes_kql`)
//! into first-class `Change` ontology nodes (`change_targets_resource` links strictly when the
//! target exists -> zero dangling links), `azure_telemetry_series` change signals with true
//! `changeTime` valid_at, and normalized changed resource IDs for Huginn ingress relay.
use crate::operational_alert_dispatcher::alert_mutes::ActiveMutes;
use std::collections::BTreeMap;

use super::defender_cves::{
    confirmed_cves, correct_cve_ids, extract_cve_ids_from_text, owning_arm_id, severity_rank,
};
#[allow(unused_imports)]
use super::*;
use crate::subscription_shield_collector::parse_iso8601_utc_ms;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ParsedArmDeltaChange {
    pub neutral_resource_id: String,
    pub scope_prefix: String,
    pub change_type: String,
    pub change_time_iso: String,
    pub changed_by: Option<String>,
    pub changed_properties: Vec<String>,
    /// The new values lower a protection or raise a cost. Whether the internet can reach the resource
    /// is judged from all its settings in `public_exposure`, never from a change.
    pub lowers_protection: Option<bool>,
}

pub(super) const DEFAULT_ARG_DELTA_MAX_ROWS: usize = 16_384;
pub(super) const MAX_ARG_DELTA_MAX_ROWS: usize = 65_536;
pub(super) const CHANGE_NODE_RETENTION_DAYS: u32 = 90;

/// Builds a deterministic, cycle-independent `Change` node identifier for an ARM
/// `resourcechanges` delta event so `ON CONFLICT (id) DO NOTHING` reliably deduplicates
/// identical events that overlapping reads of the change history return again.
#[must_use]
pub(super) fn deterministic_arg_change_node_id(ch: &ParsedArmDeltaChange) -> String {
    let event_key = format!(
        "{}|{}|{}",
        ch.neutral_resource_id, ch.change_type, ch.change_time_iso
    );
    let event_digest = sha256_hex(event_key.as_bytes());
    let resource_digest = sha256_hex(ch.neutral_resource_id.as_bytes());
    format!("change:arg:{}:{}", &event_digest[..16], &resource_digest[..12])
}

fn inspect_arg_change_diff(changes: Option<&Value>) -> (Vec<String>, Option<bool>) {
    let Some(obj) = changes.and_then(Value::as_object) else {
        return (Vec::new(), None);
    };
    let mut paths = Vec::new();
    let mut lowers_protection: Option<bool> = None;
    for (prop_key, diff_val) in obj {
        let trimmed_key = prop_key.trim();
        if !trimmed_key.is_empty() && paths.len() < 32 {
            paths.push(trimmed_key.to_string());
        }
        let key_low = trimmed_key.to_ascii_lowercase();
        let new_val = diff_val.get("newValue");
        let new_str = new_val
            .map(|v| v.as_str().map_or_else(|| v.to_string(), String::from).to_ascii_lowercase())
            .unwrap_or_default();
        if key_low.contains("publicnetworkaccess") || key_low.contains("networkaccesspolicy") {
            if new_str.contains("enabled") || new_str.contains("allowall") {
                lowers_protection = Some(true);
            } else if new_str.contains("disabled") || new_str.contains("denyall") {
                lowers_protection.get_or_insert(false);
            }
        } else if key_low.contains("allowblobpublicaccess") || key_low.contains("enablenonsslport") {
            if new_str == "true" {
                lowers_protection = Some(true);
            } else if new_str == "false" {
                lowers_protection.get_or_insert(false);
            }
        } else if key_low.contains("networkacls") && key_low.contains("defaultaction") {
            if new_str.contains("allow") {
                lowers_protection = Some(true);
            } else if new_str.contains("deny") {
                lowers_protection.get_or_insert(false);
            }
        } else if key_low.contains("disablelocalauth") || key_low.contains("enablerbacauthorization") {
            if new_str == "false" {
                lowers_protection = Some(true);
            }
        } else if key_low.contains("policysettings.mode") && new_str.contains("detection") {
            lowers_protection = Some(true);
        } else if key_low.contains("vmsize")
            || key_low.contains("sku.name")
            || key_low.contains("sku.capacity")
            || key_low.contains("agentpoolprofiles")
            || key_low.contains("workloadprofiles")
            || key_low.contains("raipolicies")
            || key_low.contains("defenderforaisettings")
        {
            let is_gpu_new = fdai_domain_core::subscription_security_shield::is_azure_gpu_sku_or_workload(
                &key_low,
                &new_str,
                &new_str,
            );
            let is_aoai_cap_or_tier = key_low.contains("sku.capacity")
                || new_str.contains("globalstandard")
                || new_str.contains("provisionedmanaged")
                || key_low.contains("raipolicies")
                || key_low.contains("defenderforaisettings");
            if is_gpu_new || is_aoai_cap_or_tier {
                lowers_protection = Some(true);
            }
        }
    }
    (paths, lowers_protection)
}

#[must_use]
pub(super) fn resolve_arg_delta_max_rows() -> usize {
    fdai_contracts::runtime_settings::var("FDAI_ARG_DELTA_MAX_ROWS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(DEFAULT_ARG_DELTA_MAX_ROWS, |n| {
            n.clamp(64, MAX_ARG_DELTA_MAX_ROWS)
        })
}

#[must_use]
pub(super) fn parse_arg_delta_change_rows_bounded(
    rows: &[Value],
    fallback_now_iso: &str,
    max_rows: usize,
) -> (Vec<ParsedArmDeltaChange>, usize) {
    let cap = max_rows.clamp(1, MAX_ARG_DELTA_MAX_ROWS);
    let overflow_count = rows.len().saturating_sub(cap);
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();
    for row in rows.iter().take(cap) {
        let target_raw = row
            .get("targetResourceId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if target_raw.len() < 20 || !target_raw.to_ascii_lowercase().starts_with("/subscriptions/") {
            continue;
        }
        let neutral_id = to_neutral_id(target_raw);
        if neutral_id.is_empty() {
            continue;
        }
        let scope_prefix = neutral_id
            .split('/')
            .next()
            .unwrap_or("scope-default")
            .to_string();
        let change_type = row
            .get("changeType")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Update")
            .to_ascii_lowercase();
        let change_time_iso = row
            .get("changeTime")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|ts| {
                ts.len() >= 19
                    && ts.len() <= 40
                    && ts.as_bytes()[4] == b'-'
                    && ts.as_bytes()[7] == b'-'
                    && !ts.chars().any(|c| c.is_control() || matches!(c, '\'' | ';' | '\\'))
            })
            .unwrap_or(fallback_now_iso)
            .to_string();
        let changed_by = row
            .get("changedBy")
            .or_else(|| row.pointer("/properties/changeAttributes/changedBy"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && s.len() <= 160 && !s.chars().any(char::is_control))
            .map(String::from);
        let (changed_properties, lowers_protection) =
            inspect_arg_change_diff(row.get("changes").or_else(|| row.pointer("/properties/changes")));
        if seen.insert((neutral_id.clone(), change_type.clone(), change_time_iso.clone())) {
            out.push(ParsedArmDeltaChange {
                neutral_resource_id: neutral_id,
                scope_prefix,
                change_type,
                change_time_iso,
                changed_by,
                changed_properties,
                lowers_protection,
            });
        }
    }
    (out, overflow_count)
}

#[cfg(test)]
#[must_use]
pub(super) fn parse_arg_delta_change_rows(
    rows: &[Value],
    fallback_now_iso: &str,
) -> Vec<ParsedArmDeltaChange> {
    parse_arg_delta_change_rows_bounded(rows, fallback_now_iso, resolve_arg_delta_max_rows()).0
}

fn is_security_critical_arm_resource(neutral_resource_id: &str) -> bool {
    let low = neutral_resource_id.to_ascii_lowercase();
    [
        "roleassignments",
        "roledefinitions",
        "authorization/locks",
        "policyassignments",
        "policyexemptions",
        "diagnosticsettings",
        "quota/quotas",
        "userassignedidentities",
        "networksecuritygroups",
        "applicationsecuritygroups",
        "privateendpoints",
        "publicipaddresses",
        "virtualnetworks",
        "bastionhosts",
        "vpngateways",
        "virtualnetworkgateways",
        "azurefirewalls",
        "firewallpolicies",
        "frontdoorwebapplicationfirewallpolicies",
        "applicationgatewaywebapplicationfirewallpolicies",
        "keyvault",
        "dbforpostgresql",
        "dbformysql",
        "sql/servers",
        "sql/managedinstances",
        "azurearcdata/sqlserverinstances",
        "documentdb/databaseaccounts",
        "kusto/clusters",
        "cache/redis",
        "storageaccounts",
        "compute/disks",
        "compute/snapshots",
        "compute/restorepointcollections",
        "batch/batchaccounts/pools",
        "cognitiveservices",
        "raipolicies",
        "defenderforaisettings",
        "machinelearningservices",
        "search/searchservices",
        "containerregistries",
        "applicationgateways",
        "frontdoor",
        "apimanagement/service",
        "web/sites",
        "app/containerapps",
        "app/managedenvironments",
        "managedclusters",
        "virtualmachines/extensions",
        "runcommand",
        "recoveryservices/vaults",
        "dataprotection/backupvaults",
        "eventgrid/namespaces",
        "eventgrid/topics",
        "servicebus/namespaces",
        "eventhub/namespaces",
        "logic/workflows",
        "automation/automationaccounts",
        "datafactory/factories",
        "codesigning/codesigningaccounts",
        "purview/accounts",
        "fabric/capacities",
        "awsconnector/s3buckets",
        "awsconnector/s3bucketpolicies",
        "hybridconnectivity/publiccloudconnectors",
        "operationalinsights/workspaces",
    ]
    .iter()
    .any(|needle| low.contains(needle))
}

const MASS_DELETE_COALESCE_THRESHOLD: usize = 5;

fn is_ephemeral_high_churn_resource(neutral_resource_id: &str) -> bool {
    let low = neutral_resource_id.to_ascii_lowercase();
    low.contains("compute/disks/")
        || low.contains("network/networkinterfaces/")
        || low.contains("compute/restorepointcollections/")
        || low.contains("resources/deployments/")
}

fn is_benign_metadata_only_change(ch: &ParsedArmDeltaChange) -> bool {
    if ch.lowers_protection == Some(true) || ch.changed_properties.is_empty() {
        return false;
    }
    ch.changed_properties.iter().all(|p| {
        let low = p.to_ascii_lowercase();
        low.starts_with("tags")
            || low.contains("etag")
            || low.contains("provisioningstate")
            || low.contains("lastmodified")
            || low.contains("heartbeat")
            || low.contains("lastupdated")
            || low.ends_with(".status")
            || low == "properties.status"
    })
}

fn extract_resource_type_bucket(neutral_resource_id: &str) -> String {
    let low = neutral_resource_id.to_ascii_lowercase();
    let parts: Vec<&str> = low.split('/').filter(|s| !s.is_empty()).collect();
    if let Some(pos) = parts.iter().position(|p| p.starts_with("microsoft.")) {
        if let Some(kind) = parts.get(pos + 1) {
            return format!("{}/{kind}", parts[pos]);
        }
        return parts[pos].to_string();
    }
    String::from("arm.resource")
}

/// Converts high-risk ARM `resourcechanges` deltas into real-time admin alert signals with
/// diff-aware benign-metadata suppression, ephemeral high-churn dampening, and mass-deletion
/// burst coalescing (>= 5 deletions in same subscription & type -> 1 critical wiper-burst alert).
/// Overlapping reads return a change more than once, so only one that `is_new` raises an alert. The
/// known ones still count towards a burst.
#[must_use]
pub(super) fn build_admin_alerts_from_arg_deltas(
    changes: &[ParsedArmDeltaChange],
    is_new: impl Fn(&ParsedArmDeltaChange) -> bool,
    mutes: &ActiveMutes,
) -> Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> {
    let mut delete_groups: BTreeMap<(String, String), Vec<&ParsedArmDeltaChange>> = BTreeMap::new();
    for ch in changes {
        if ch.change_type.eq_ignore_ascii_case("delete") {
            let bucket = extract_resource_type_bucket(&ch.neutral_resource_id);
            delete_groups
                .entry((ch.scope_prefix.clone(), bucket))
                .or_default()
                .push(ch);
        }
    }

    let mut alerts = Vec::new();
    let mut coalesced_delete_keys: BTreeSet<(String, String)> = BTreeSet::new();
    for ((scope, bucket), group) in &delete_groups {
        if group.len() >= MASS_DELETE_COALESCE_THRESHOLD {
            coalesced_delete_keys.insert((scope.clone(), bucket.clone()));
            let is_told = |ch: &&&ParsedArmDeltaChange| {
                is_new(ch) && !mutes.covers_mass_deletion(ch.changed_by.as_deref().unwrap_or_default(), &ch.neutral_resource_id)
            };
            if !group.iter().any(|ch| is_told(&ch)) {
                continue;
            }
            // A read after a longer stop covers more time, and then the deletions are no burst.
            let at = |ch: &&ParsedArmDeltaChange| parse_iso8601_utc_ms(&ch.change_time_iso);
            let first = group.iter().filter_map(at).min().unwrap_or_default();
            let last = group.iter().filter_map(at).max().unwrap_or_default();
            let at_once = last - first <= 2 * super::change_window::OVERLAP_MS;
            let sample_names: Vec<&str> = group
                .iter()
                .take(4)
                .map(|c| c.neutral_resource_id.rsplit('/').next().unwrap_or("resource"))
                .collect();
            alerts.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
                dedup_key: format!("arm-delta-burst:delete:{scope}:{bucket}"),
                source: String::from("azure_inventory_observer"),
                severity: String::from("critical"),
                scope: scope.clone(),
                title: if at_once {
                    format!("Mass ARM DELETE burst detected ({} x {bucket} in {scope})", group.len())
                } else {
                    format!("Many ARM deletions found ({} x {bucket} in {scope})", group.len())
                },
                body: format!(
                    "Observed {} ARM deletions for {bucket} in {scope} (sample: {})",
                    group.len(),
                    sample_names.join(", ")
                ),
                korean: Some((
                    format!("{}리소스 {}개가 삭제됐습니다", if at_once { "짧은 시간에 " } else { "" }, group.len()),
                    format!("종류: {bucket} | 삭제된 리소스: {}", sample_names.join(", ")),
                )),
                recommended_action: String::from(
                    "verify_mass_deletion_change_ticket_and_contain_wiper_risk",
                ),
                requires_hil_approval: true,
            });
        }
    }

    for ch in changes.iter().filter(|ch| is_new(ch)) {
        let is_delete = ch.change_type.eq_ignore_ascii_case("delete");
        let is_sec_critical = is_security_critical_arm_resource(&ch.neutral_resource_id);
        let is_ephemeral = is_ephemeral_high_churn_resource(&ch.neutral_resource_id);
        if is_delete {
            let bucket = extract_resource_type_bucket(&ch.neutral_resource_id);
            if coalesced_delete_keys.contains(&(ch.scope_prefix.clone(), bucket)) {
                continue;
            }
        } else {
            let low_id = ch.neutral_resource_id.to_ascii_lowercase();
            let is_compute_gpu_or_exposure = (low_id.contains("compute/virtualmachines")
                || low_id.contains("compute/virtualmachinescalesets"))
                && ch.lowers_protection == Some(true);
            if (!is_sec_critical && !is_compute_gpu_or_exposure)
                || is_benign_metadata_only_change(ch)
            {
                continue;
            }
            if is_ephemeral && ch.lowers_protection != Some(true) {
                continue;
            }
        }
        let low = ch.neutral_resource_id.to_ascii_lowercase();
        let severity = if (is_delete && !is_ephemeral)
            || low.contains("roleassignments")
            || low.contains("roledefinitions")
            || low.contains("cognitiveservices/accounts/deployments")
            || low.contains("raipolicies")
            || low.contains("defenderforaisettings")
            || (ch.lowers_protection == Some(true)
                && (low.contains("virtualmachines")
                    || low.contains("cognitiveservices")
                    || low.contains("managedclusters")))
        {
            "critical"
        } else if is_delete && is_ephemeral {
            "medium"
        } else {
            "high"
        };
        let who = ch.changed_by.as_deref().unwrap_or_default();
        if ch.lowers_protection != Some(true) && mutes.covers_change(&ch.neutral_resource_id, who, &ch.neutral_resource_id, severity) {
            continue;
        }
        let props_summary = if ch.changed_properties.is_empty() {
            String::from("none")
        } else {
            ch.changed_properties
                .iter()
                .take(6)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        };
        alerts.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
            // A change is reported once, so another change of the same resource needs its own key.
            dedup_key: format!(
                "arm-delta:{}:{}:{}",
                ch.change_type,
                ch.neutral_resource_id,
                &sha256_hex(format!("{:?}|{:?}", ch.changed_properties, ch.lowers_protection).as_bytes())[..8]
            ),
            source: String::from("azure_inventory_observer"),
            severity: String::from(severity),
            scope: ch.scope_prefix.clone(),
            title: format!(
                "Real-time ARM {} detected on {}",
                ch.change_type.to_ascii_uppercase(),
                ch.neutral_resource_id.rsplit('/').next().unwrap_or("resource")
            ),
            body: format!(
                "ARM resourcechange ({}) observed at {} for {} (changed_props=[{}], lowers_protection={:?}, actor={})",
                ch.change_type,
                ch.change_time_iso,
                ch.neutral_resource_id,
                props_summary,
                ch.lowers_protection,
                ch.changed_by.as_deref().unwrap_or("unknown")
            ),
            korean: {
                let name = ch.neutral_resource_id.rsplit('/').next().unwrap_or("resource");
                let what = if is_delete { "삭제됐습니다" } else { "바뀌었습니다" };
                let who = ch.changed_by.as_deref().map(|who| format!("실행 계정: {who}")).unwrap_or_default();
                let props = if ch.changed_properties.is_empty() { String::new() } else { format!("바뀐 항목: {props_summary}") };
                let when = format!("변경 시각(UTC): {}", ch.change_time_iso.get(..16).unwrap_or(&ch.change_time_iso).replace('T', " "));
                let body: Vec<String> = [when, who, props].into_iter().filter(|part| !part.is_empty()).collect();
                Some((format!("보안에 중요한 리소스가 {what}: {name}"), body.join(" | ")))
            },
            recommended_action: if is_delete {
                String::from("verify_deletion_change_ticket_and_restore_if_unplanned")
            } else {
                String::from("inspect_security_posture_delta_and_reconcile_policy")
            },
            requires_hil_approval: true,
        });
    }
    alerts
}

const LATE_AFTER_MS: i64 = 60 * 60 * 1_000;
/// So few late alerts are easier to read one by one.
const FEW_LATE: usize = 3;

/// One message about what changed while nobody read the changes.
fn calm_late_alerts(
    late: Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal>,
) -> Vec<crate::realtime_admin_alert_bridge::AdminAlertSignal> {
    if late.len() <= FEW_LATE {
        return late;
    }
    let count = late.len();
    let critical = late.iter().filter(|one| one.severity == "critical").count();
    let (mut ko, mut en) = (Vec::new(), Vec::new());
    let mut first: Vec<_> = late.iter().collect();
    first.sort_by_key(|one| one.severity != "critical");
    for one in first.iter().take(5) {
        ko.push(one.korean.as_ref().map_or(one.title.as_str(), |(title, _)| title.as_str()));
        en.push(one.title.as_str());
    }
    let keys: Vec<&str> = late.iter().map(|one| one.dedup_key.as_str()).collect();
    let scopes: BTreeSet<&str> = late.iter().map(|one| one.scope.as_str()).collect();
    vec![crate::realtime_admin_alert_bridge::AdminAlertSignal {
        dedup_key: format!("arm-delta-late:{}", &sha256_hex(keys.join("\n").as_bytes())[..16]),
        source: String::from("azure_inventory_observer"),
        severity: String::from(if critical > 0 { "critical" } else { "high" }),
        scope: if scopes.len() == 1 { late[0].scope.clone() } else { String::new() },
        title: format!("{count} important resource changes while FDAI did not read"),
        body: format!("{critical} of them are critical | {} | The change history in the Console has each of them", en.join(" | ")),
        korean: Some((
            format!("FDAI가 읽지 못한 동안 바뀐 중요한 리소스 {count}건"),
            format!("그중 위험이 큰 변경 {critical}건 | {} | 하나하나의 내용은 콘솔의 변경 기록에 있습니다", ko.join(" | ")),
        )),
        recommended_action: String::from("review_what_changed_while_stopped"),
        requires_hil_approval: false,
    }]
}

/// Ends the findings and alerts about unapproved changes where nobody manages changes here. An earlier
/// version reported every change of such an installation.
pub(super) async fn end_unauthorized_changes_without_change_management(pg_cfg: &PgConnectionConfig) {
    const SQL: &str = "WITH unmanaged AS (SELECT 1 WHERE NOT EXISTS (SELECT 1 FROM change_request)), \
           ended AS (DELETE FROM unauthorized_change_finding \
             WHERE source_feed = 'azure_inventory_observer' AND matched_change_id IS NULL \
               AND EXISTS (SELECT 1 FROM unmanaged)) \
         UPDATE state_kv SET updated_at = NOW(), value = value || jsonb_build_object( \
             'state', 'resolved', 'resolved_at', to_char(NOW() AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
             'resolution_reason', 'no_change_request_exists') \
         WHERE key LIKE 'runtime:operational-alert:%' AND value->>'category' = 'unauthorized_change' \
           AND value->>'source_table' = 'azure_inventory_observer' \
           AND COALESCE(value->>'state', 'open') IN ('open', 'acknowledged') \
           AND EXISTS (SELECT 1 FROM unmanaged)";
    let Ok(mut client) = PgWireClient::checkout_pooled(pg_cfg).await else { return };
    if let Err(err) = client.simple_query(SQL).await {
        eprintln!("[azure-inventory-observer] unapproved change findings not ended: {err}");
    }
    PgWireClient::checkin_pooled(pg_cfg, client).await;
}

/// What became of the change rows of one read.
#[derive(Debug, Default)]
pub(super) struct StoredChanges {
    pub(super) changed_ids: Vec<String>,
    /// The rows from the start that were looked at. The rest did not fit into one round.
    pub(super) rows_taken: usize,
    /// Every row that was looked at is stored. Otherwise the same rows have to be read again.
    pub(super) complete: bool,
}

/// The changes that have no node yet.
async fn unknown_changes(client: &mut PgWireClient, parsed: &[ParsedArmDeltaChange]) -> Result<BTreeSet<String>, String> {
    let mut unknown: BTreeSet<String> = parsed.iter().map(deterministic_arg_change_node_id).collect();
    let ids: Vec<String> = unknown.iter().map(|id| pg_quote_literal(id)).collect();
    for part in ids.chunks(1_000) {
        // fdai-ignore: fdai-ql/rust-sqli-format reason=every id is a hash made here and is quoted
        let sql = format!("SELECT id FROM ontology_resource WHERE id IN ({})", part.join(","));
        for row in client.simple_query(&sql).await?.rows {
            if let Some(id) = row.first().and_then(Option::as_deref) {
                unknown.remove(id);
            }
        }
    }
    Ok(unknown)
}

pub(super) async fn persist_arg_delta_changes(
    pg_cfg: &PgConnectionConfig,
    rows: &[Value],
    cycle_seq: u64,
    now_iso: &str,
    own: &super::own_update::OwnUpdates,
) -> StoredChanges {
    let max_rows = resolve_arg_delta_max_rows();
    let (mut parsed, overflow_count) = parse_arg_delta_change_rows_bounded(rows, now_iso, max_rows);
    // The next read returns these again, and then the Activity Log shows who made them.
    parsed.retain(|ch| !own.waits(&deterministic_arg_change_node_id(ch)));
    let mut stored = StoredChanges { rows_taken: rows.len() - overflow_count, complete: true, ..StoredChanges::default() };
    if parsed.is_empty() {
        return stored;
    }
    // People are told before the change is stored. A stop in between repeats an alert and loses none.
    let unknown = async {
        let mut client = PgWireClient::checkout_pooled(pg_cfg).await?;
        let unknown = unknown_changes(&mut client, &parsed).await?;
        let mutes = ActiveMutes::load(&mut client).await;
        PgWireClient::checkin_pooled(pg_cfg, client).await;
        Ok::<_, String>((unknown, mutes))
    }
    .await;
    let (unknown, mutes) = match unknown {
        Ok(read) => read,
        Err(err) => {
            eprintln!("[azure-inventory-observer] stored changes not read: {err}");
            stored.complete = false;
            return stored;
        }
    };
    let is_new = |ch: &ParsedArmDeltaChange| unknown.contains(&deterministic_arg_change_node_id(ch));
    // Azure shows a change after a few minutes. What is older was read after a stop, and then many are due at once.
    let late_before = parse_iso8601_utc_ms(now_iso).unwrap_or_default() - LATE_AFTER_MS;
    let is_late = |ch: &ParsedArmDeltaChange| parse_iso8601_utc_ms(&ch.change_time_iso).is_some_and(|at| at < late_before);
    let (ours, told): (Vec<_>, Vec<_>) = parsed.iter().cloned().partition(|ch| own.has(&deterministic_arg_change_node_id(ch)));
    if !ours.is_empty() {
        eprintln!("[azure-inventory-observer] {} changes belong to an update of FDAI", ours.len());
    }
    let mut delta_alerts = build_admin_alerts_from_arg_deltas(&told, |ch| is_new(ch) && !is_late(ch), &mutes);
    delta_alerts.extend(calm_late_alerts(build_admin_alerts_from_arg_deltas(&told, |ch| is_new(ch) && is_late(ch), &mutes)));
    if overflow_count > 0 {
        delta_alerts.push(crate::realtime_admin_alert_bridge::AdminAlertSignal {
            dedup_key: String::from("arm-delta:overflow"),
            source: String::from("azure_inventory_observer"),
            severity: String::from("critical"),
            scope: String::from("multi-subscription"),
            title: format!("ARM delta burst exceeded batch cap ({overflow_count} rows deferred)"),
            body: format!(
                "Observed {} ARM delta rows exceeding cap {max_rows}; the next cycle reads the rest.",
                rows.len()
            ),
            korean: Some((
                String::from("리소스 변경이 한꺼번에 너무 많이 발생했습니다"),
                format!("변경 {}건 중 {overflow_count}건은 다음 수집에서 이어서 처리합니다.", rows.len()),
            )),
            recommended_action: String::from("trigger_full_inventory_reconcile_and_inspect_burst"),
            requires_hil_approval: false,
        });
    }
    if !delta_alerts.is_empty() {
        let _ = crate::realtime_admin_alert_bridge::dispatch_realtime_admin_alerts(&delta_alerts);
    }
    if let Ok(mut client) = PgWireClient::checkout_pooled(pg_cfg).await {
        for ch in parsed.iter().filter(|ch| is_new(ch)) {
            let chg_id = deterministic_arg_change_node_id(ch);
            let kind = format!("arm.resourcechange.{}", ch.change_type);
            let change = crate::change_nodes::ObservedChange {
                id: &chg_id,
                kind: &kind,
                target_ref: &ch.neutral_resource_id,
                actor_ref: ch.changed_by.as_deref().unwrap_or(""),
                occurred_at: &ch.change_time_iso,
                evidence_ref: &chg_id,
                details: json!({
                    "name": format!("ARM {} {}", ch.change_type, ch.neutral_resource_id.rsplit('/').next().unwrap_or("resource")),
                    "type": kind,
                    "change_type": ch.change_type,
                    "changed_by": ch.changed_by,
                    "changed_properties": ch.changed_properties,
                    "lowers_protection": ch.lowers_protection,
                    "effective_at": ch.change_time_iso,
                    "source": OBSERVER_SOURCE_IDENTITY,
                }),
            };
            let rid_q = pg_quote_literal(&ch.neutral_resource_id);
            // Always persist the Change node (including deletions/ephemeral resources for forensic
            // audit). It is new only once, so sliding-window replays do not duplicate links,
            // telemetry points, or unauthorized-change alerts.
            match client.simple_query(&change.node_sql(false)).await {
                Ok(inserted) if inserted.rows.is_empty() => continue,
                Ok(_) => {}
                Err(err) => {
                    eprintln!("[azure-inventory-observer] change node not stored: {err}");
                    stored.complete = false;
                    continue;
                }
            }
            if let Err(err) = client.simple_query(&change.link_sql()).await {
                eprintln!("[azure-inventory-observer] change link not stored: {err}");
            }
            let val = if ch.change_type == "delete" { -1.0 } else { 1.0 };
            crate::azure_log_observer_telemetry::persist_telemetry_series_point(
                &mut client,
                &ch.scope_prefix,
                &ch.neutral_resource_id,
                "arm.resourcechange",
                &format!("arm_change_{}", ch.change_type),
                &ch.change_time_iso,
                val,
                "ok",
                Some(&chg_id),
            )
            .await;
            // Skip unauthorized_change alert noise on benign metadata/tag/heartbeat updates while
            // preserving the Change ontology node and telemetry series above for forensic audit.
            if !ch.change_type.eq_ignore_ascii_case("delete") && is_benign_metadata_only_change(ch) {
                stored.changed_ids.push(ch.neutral_resource_id.clone());
                continue;
            }
            // Reconcile against approved `change_request` windows; record unmatched changes as
            // `unauthorized_change_finding` (0003_change_management.sql).
            // Without any change request nothing was ever approved here, so nothing is judged.
            // An undone request was approved, and undoing it is part of the same change.
            let time_q = pg_quote_literal(&ch.change_time_iso);
            let finding_id = format!("unchg:{}", &sha256_hex(chg_id.as_bytes())[..24]);
            let fid_q = pg_quote_literal(&finding_id);
            let sev = if ch.change_type == "delete" { "critical" } else { "high" };
            let sev_q = pg_quote_literal(sev);
            let actor_q = pg_quote_literal(ch.changed_by.as_deref().unwrap_or("azure-arm-delta"));
            let unchg_sql = format!(
                "INSERT INTO unauthorized_change_finding (finding_id, resource_id, actor_principal, source_feed, severity) \
                 SELECT {fid_q}, {rid_q}, {actor_q}, 'azure_inventory_observer', {sev_q} \
                 WHERE EXISTS (SELECT 1 FROM change_request) AND NOT EXISTS ( \
                     SELECT 1 FROM change_request cr \
                     WHERE cr.state IN ('approved', 'implementing', 'verifying', 'closed', 'rolled_back') \
                       AND ({rid_q} = rtrim(lower(cr.target_scope), '/') \
                         OR starts_with({rid_q}, rtrim(lower(cr.target_scope), '/') || '/') \
                         OR jsonb_exists(cr.affected_resources, {rid_q})) \
                       AND (cr.planned_start_utc IS NULL OR cr.planned_end_utc IS NULL \
                         OR {time_q}::timestamptz BETWEEN cr.planned_start_utc AND cr.planned_end_utc) \
                 ) \
                 ON CONFLICT (finding_id) DO NOTHING;"
            );
            // `operational_alert_dispatcher::change_alerts` tells people about the findings.
            if let Err(err) = client.simple_query(&unchg_sql).await {
                eprintln!("[azure-inventory-observer] change without a request not stored: {err}");
            }
            stored.changed_ids.push(ch.neutral_resource_id.clone());
        }
        if cycle_seq > 0 && cycle_seq % 60 == 0 {
            let prune_sql = format!(
                "WITH expired AS ( \
                     SELECT id FROM ontology_resource \
                     WHERE object_type = 'Change' \
                       AND created_at < NOW() - INTERVAL '{CHANGE_NODE_RETENTION_DAYS} days' \
                     LIMIT 5000 \
                 ), del_links AS ( \
                     DELETE FROM ontology_link \
                     WHERE from_id IN (SELECT id FROM expired) \
                        OR to_id IN (SELECT id FROM expired) \
                 ) \
                 DELETE FROM ontology_resource \
                 WHERE id IN (SELECT id FROM expired);"
            );
            let _ = client.simple_query(&prune_sql).await;
        }
        PgWireClient::checkin_pooled(pg_cfg, client).await;
    } else {
        stored.complete = false;
    }
    stored
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CloudPostureFindingRecord {
    pub rule_id: String,
    pub resource_ref: String,
    pub severity: String,
    /// Whether Azure or the rule catalog rated the finding.
    pub is_rated: bool,
    pub source_provider: &'static str,
    pub title: String,
    pub cve_ids: Vec<String>,
}

fn sanitize_rule_slug(raw: &str) -> String {
    let mut slug = String::with_capacity(raw.len().min(64));
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') && !slug.is_empty() {
            slug.push('-');
        }
        if slug.len() >= 56 {
            break;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        String::from("finding")
    } else {
        trimmed.to_string()
    }
}

pub(super) fn is_guid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == '-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

const AZURE_POLICY_TITLE_PREFIX: &str = "Azure Policy NonCompliant: ";

/// Finding title from the most readable policy name in the row. A built-in definition name is a GUID,
/// so a display name or the reference name inside the initiative wins over it.
fn azure_policy_title(props: &Value, policy_name: &str) -> String {
    let readable = [
        "policyDefinitionDisplayName",
        "policyDefinitionName",
        "policyDefinitionReferenceId",
    ]
    .iter()
    .filter_map(|key| props.get(*key).and_then(Value::as_str))
    .map(str::trim)
    .find(|name| !name.is_empty() && !is_guid(name) && name.parse::<u64>().is_err());
    format!(
        "{AZURE_POLICY_TITLE_PREFIX}{}",
        readable.unwrap_or(policy_name)
    )
}

/// The definition GUID of an `azure-policy.<guid>` rule, when its name can be looked up in the catalog.
fn azure_policy_rule_guid(rule_id: &str) -> Option<&str> {
    rule_id
        .strip_prefix("azure-policy.")
        .filter(|id| is_guid(id))
}

/// Severity of an Azure Policy violation that the rule catalog does not rate. Azure reports none,
/// and the details of the finding say that nobody rated it.
const UNRATED_POLICY_SEVERITY: &str = "medium";

/// Display name and severity of the given built-in policy definitions from the materialized rule
/// catalog, keyed by lowercase GUID. `None` means that the catalog could not be read.
async fn load_policy_rules(
    client: &mut PgWireClient,
    guids: &BTreeSet<String>,
) -> Option<BTreeMap<String, (String, String)>> {
    if guids.is_empty() {
        return Some(BTreeMap::new());
    }
    let in_list = guids
        .iter()
        .map(|g| pg_quote_literal(g))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT lower(d.value->'parameters'->>'azure_policy_name'), \
                COALESCE(d.value->'parameters'->>'azure_policy_display_name', ''), \
                lower(COALESCE(d.value->>'severity', '')) \
         FROM state_kv kv, jsonb_each(kv.value->'details') d \
         WHERE kv.key = {} AND lower(d.value->'parameters'->>'azure_policy_name') IN ({in_list})",
        pg_quote_literal(crate::catalog_materializer::RULE_LIST_KEY),
    );
    let Ok(result) = client.simple_query(&sql).await else {
        eprintln!("azure_policy_rule_lookup_failed");
        return None;
    };
    let rules = result
        .rows
        .iter()
        .filter_map(|row| {
            let cell = |index: usize| Some(row.get(index)?.as_deref()?.trim().to_string());
            Some((cell(0).filter(|guid| !guid.is_empty())?, (cell(1)?, cell(2)?)))
        })
        .collect();
    Some(rules)
}

/// Takes the name and the severity of each Azure Policy finding from the rule catalog.
fn apply_policy_rules(
    findings: &mut [CloudPostureFindingRecord],
    rules: &BTreeMap<String, (String, String)>,
) {
    for finding in findings {
        let Some((name, severity)) =
            azure_policy_rule_guid(&finding.rule_id).and_then(|guid| rules.get(guid))
        else {
            continue;
        };
        if !name.is_empty() {
            finding.title = format!("{AZURE_POLICY_TITLE_PREFIX}{name}");
        }
        if matches!(severity.as_str(), "critical" | "high" | "medium" | "low") {
            finding.severity.clone_from(severity);
            finding.is_rated = true;
        }
    }
}

/// Corrects the severity and the name of open Azure Policy findings that differ from what is known now.
async fn correct_policy_severities(
    client: &mut PgWireClient,
    findings: &[CloudPostureFindingRecord],
) {
    // One line per rule: two initiatives can call the same definition by different reference names.
    let ratings: BTreeMap<&str, String> = findings
        .iter()
        .rev()
        .filter(|finding| finding.source_provider == "azure_policy")
        .map(|finding| {
            let name = finding.title.strip_prefix(AZURE_POLICY_TITLE_PREFIX).unwrap_or("");
            let title = if name.is_empty() || is_guid(name) { "" } else { finding.title.as_str() };
            let rating = format!(
                "({}, {}, {}, {})",
                pg_quote_literal(&finding.rule_id),
                pg_quote_literal(&finding.severity),
                finding.is_rated,
                pg_quote_literal(title)
            );
            (finding.rule_id.as_str(), rating)
        })
        .collect();
    if ratings.is_empty() {
        return;
    }
    let sql = format!(
        "UPDATE ontology_finding f SET severity = r.severity, \
                details = f.details || jsonb_build_object('severity_rated', r.rated) \
                  || CASE WHEN r.title = '' THEN '{{}}'::jsonb ELSE jsonb_build_object('observation', r.title) END \
         FROM (VALUES {}) AS r(rule_id, severity, rated, title) \
         WHERE f.rule_id = r.rule_id AND f.state = 'open' \
           AND f.details->>'source_provider' = 'azure_policy' \
           AND (f.severity <> r.severity \
                OR (f.details->>'severity_rated') IS DISTINCT FROM r.rated::text \
                OR (r.title <> '' AND (f.details->>'observation') IS DISTINCT FROM r.title))",
        ratings.into_values().collect::<Vec<_>>().join(", ")
    );
    if client.simple_query(&sql).await.is_err() {
        eprintln!("azure_policy_severity_correction_failed");
    }
}

/// Normalizes live ARG `securityresources` (Defender for Cloud assessments & CVE sub-assessments)
/// and `policyresources` (Azure Policy NonCompliant states) into deterministic `ontology_finding`
/// candidates plus a deduplicated live cloud CVE catalog list.
#[must_use]
pub(super) fn parse_defender_and_policy_findings(
    defender_rows: &[Value],
    policy_rows: &[Value],
) -> (Vec<CloudPostureFindingRecord>, Vec<String>) {
    let mut findings = Vec::new();
    let mut seen_pairs: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut live_cves: BTreeSet<String> = BTreeSet::new();

    for row in defender_rows {
        let props = row.get("properties").unwrap_or(&Value::Null);
        let status = props
            .pointer("/status/code")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !status.eq_ignore_ascii_case("Unhealthy") {
            continue;
        }
        let target_raw = props
            .pointer("/resourceDetails/Id")
            .or_else(|| props.pointer("/resourceDetails/id"))
            .or_else(|| props.pointer("/resourceDetails/ResourceId"))
            .and_then(Value::as_str)
            .or_else(|| row.get("id").and_then(Value::as_str))
            .map(owning_arm_id)
            .unwrap_or("")
            .trim();
        let resource_ref = if target_raw.to_ascii_lowercase().starts_with("/subscriptions/") {
            to_neutral_id(target_raw)
        } else {
            target_raw.to_ascii_lowercase()
        };
        if resource_ref.is_empty() {
            continue;
        }
        let display = props
            .get("displayName")
            .and_then(Value::as_str)
            .or_else(|| row.get("name").and_then(Value::as_str))
            .unwrap_or("Defender unhealthy assessment")
            .trim();
        let severity = props
            .pointer("/status/severity")
            .or_else(|| props.pointer("/metadata/severity"))
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .trim()
            .to_ascii_lowercase();
        let sev_norm = match severity.as_str() {
            "critical" | "high" | "medium" | "low" => severity,
            _ => String::from("medium"),
        };
        let sub_id_hint = props
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("");
        let cve_blob = props
            .pointer("/additionalData")
            .map(Value::to_string)
            .unwrap_or_default();
        let cve_ids = extract_cve_ids_from_text(&format!("{display} {sub_id_hint} {cve_blob}"));
        for c in &cve_ids {
            live_cves.insert(c.clone());
        }
        let rule_id = if let Some(primary_cve) = cve_ids.first() {
            format!("defender.cve.{}", primary_cve.to_ascii_lowercase())
        } else {
            format!("defender.assessment.{}", sanitize_rule_slug(display))
        };
        // Two images of one registry can report the same CVE next to different ones.
        let key = (rule_id.clone(), resource_ref.clone());
        if let Some(index) = seen_pairs.get(&key) {
            let finding: &mut CloudPostureFindingRecord = &mut findings[*index];
            finding.cve_ids.extend(cve_ids);
            finding.cve_ids.sort();
            finding.cve_ids.dedup();
            if severity_rank(&sev_norm) < severity_rank(&finding.severity) {
                finding.severity = sev_norm;
            }
        } else {
            seen_pairs.insert(key, findings.len());
            findings.push(CloudPostureFindingRecord {
                rule_id,
                resource_ref,
                severity: sev_norm,
                is_rated: true,
                source_provider: "defender_for_cloud",
                title: display.chars().take(180).collect(),
                cve_ids,
            });
        }
    }

    for row in policy_rows {
        let props = row.get("properties").unwrap_or(&Value::Null);
        let state = props
            .get("complianceState")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !state.eq_ignore_ascii_case("NonCompliant") {
            continue;
        }
        let target_raw = props
            .get("resourceId")
            .and_then(Value::as_str)
            .or_else(|| row.get("id").and_then(Value::as_str))
            .unwrap_or("")
            .trim();
        let resource_ref = if target_raw.to_ascii_lowercase().starts_with("/subscriptions/") {
            to_neutral_id(target_raw)
        } else {
            target_raw.to_ascii_lowercase()
        };
        if resource_ref.is_empty() {
            continue;
        }
        let policy_name = props
            .get("policyDefinitionName")
            .or_else(|| props.get("policyAssignmentName"))
            .and_then(Value::as_str)
            .unwrap_or("policy-noncompliant")
            .trim();
        let rule_id = format!("azure-policy.{}", sanitize_rule_slug(policy_name));
        if seen_pairs.insert((rule_id.clone(), resource_ref.clone()), findings.len()).is_none() {
            findings.push(CloudPostureFindingRecord {
                rule_id,
                resource_ref,
                severity: String::from(UNRATED_POLICY_SEVERITY),
                is_rated: false,
                source_provider: "azure_policy",
                title: azure_policy_title(props, policy_name),
                cve_ids: Vec::new(),
            });
        }
    }

    (findings, live_cves.into_iter().collect())
}

/// The scopes of the requested subscriptions that Azure returned rows for. Resource Graph leaves out a
/// subscription that the identity cannot read, without an error.
pub(super) fn read_scopes(subscriptions: &[String], rows: &[Value]) -> BTreeSet<String> {
    let returned: BTreeSet<String> = rows
        .iter()
        .filter_map(|row| row.get("id").and_then(Value::as_str))
        .map(|id| super::extract_subscription_from_arm_id(id).to_ascii_lowercase())
        .collect();
    subscriptions
        .iter()
        .filter(|id| returned.contains(&id.trim().to_ascii_lowercase()))
        .map(|id| super::scope_prefix_for_subscription(id))
        .collect()
}

/// Persists live Defender for Cloud & Azure Policy findings into `ontology_finding` (deduplicated
/// against open findings) and publishes the CVEs of known resources into `state_kv`
/// (`runtime:cloud-defender-cves:v1`) for Operations & Governance console posture parity.
/// Only a finding of a subscription in `read_scopes` can end, because the rows say nothing about the
/// others.
pub(super) async fn persist_cloud_security_posture_findings(
    pg_cfg: &PgConnectionConfig,
    defender_rows: &[Value],
    defender_complete: bool,
    policy_rows: &[Value],
    policy_complete: bool,
    read_scopes: &BTreeSet<String>,
    now_iso: &str,
) -> (usize, usize) {
    let (mut findings, live_cves) = parse_defender_and_policy_findings(defender_rows, policy_rows);
    if findings.is_empty() && live_cves.is_empty() && !defender_complete && !policy_complete {
        return (0, 0);
    }
    let Ok(mut client) = PgWireClient::checkout_pooled(pg_cfg).await else {
        return (0, 0);
    };
    // `(rule, resource)` to the finding id, and whether Forseti already knows the finding.
    let mut existing_open: BTreeMap<(String, String), (String, bool)> = BTreeMap::new();
    if let Ok(q) = client
        .simple_query(
            "SELECT rule_id, resource_ref, id::text, EXISTS (SELECT 1 FROM agent_state \
               WHERE agent = 'Forseti' AND key IN ('open:' || ontology_finding.id, \
                 'judge:' || ontology_finding.id || ':opened'))::text FROM ontology_finding \
             WHERE state = 'open' \
               AND details->>'source_provider' IN ('defender_for_cloud', 'azure_policy') \
               AND (rule_id LIKE 'defender.%' OR rule_id LIKE 'azure-policy.%')",
        )
        .await
    {
        for row in &q.rows {
            let r = row.first().and_then(|v| v.as_deref()).unwrap_or("").trim();
            let t = row.get(1).and_then(|v| v.as_deref()).unwrap_or("").trim();
            if !r.is_empty() && !t.is_empty() {
                let cell = |index: usize| row.get(index).and_then(|v| v.as_deref()).unwrap_or("");
                let known = (cell(2).to_string(), cell(3) == "true");
                existing_open.insert((r.to_string(), t.to_string()), known);
            }
        }
    }

    let policy_guids: BTreeSet<String> = findings
        .iter()
        .filter_map(|f| azure_policy_rule_guid(&f.rule_id).map(str::to_string))
        .collect();
    // Without the catalog, a stored rating is better than none.
    if let Some(rules) = load_policy_rules(&mut client, &policy_guids).await {
        apply_policy_rules(&mut findings, &rules);
        correct_policy_severities(&mut client, &findings).await;
    }

    correct_cve_ids(&mut client, &findings).await;

    let mut inserted = 0usize;
    for f in &findings {
        // Forseti judges these findings, and Bragi announces the severe ones.
        let change = |finding_id: &str| {
            json!({
                "change": "opened",
                "finding_id": finding_id,
                "rule_id": f.rule_id,
                "rule_title": f.title,
                "action_type": "",
                "category": "security",
                "severity": f.severity,
                "resource_ref": f.resource_ref,
                "source_provider": f.source_provider,
                "alert_kind": if f.cve_ids.is_empty() {
                    "cloud_security_posture_drift"
                } else {
                    "defender_cve_confirmed"
                },
                "reason": "reported_by_the_cloud_provider",
                "observation": format!("{} on {}", f.rule_id, f.resource_ref),
            })
        };
        if let Some((finding_id, known)) =
            existing_open.get(&(f.rule_id.clone(), f.resource_ref.clone()))
        {
            if !known {
                let change = change(finding_id);
                if crate::agent_runtime::remember_findings(&mut client, &[change]).await.is_err() {
                    eprintln!("azure_posture_finding_judgment_queue_failed");
                }
            }
            continue;
        }
        let details = json!({
            "evaluator": OBSERVER_SOURCE_IDENTITY,
            "source_provider": f.source_provider,
            "observation": f.title,
            "cve_ids": f.cve_ids,
            "severity_rated": f.is_rated,
            "execution_authority": false,
        });
        let rref_lit = pg_quote_literal(&f.resource_ref);
        let rule_lit = pg_quote_literal(&f.rule_id);
        let ins_sql = format!(
            "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, details, detected_at) \
             SELECT {rule_lit}, r.id, {}, 'open', {}::jsonb, {}::timestamptz \
             FROM ontology_resource r WHERE r.id = {rref_lit} \
               AND NOT EXISTS (SELECT 1 FROM ontology_finding \
                 WHERE rule_id = {rule_lit} AND resource_ref = r.id AND state = 'open') \
             RETURNING id",
            pg_quote_literal(&f.severity),
            pg_quote_literal(&details.to_string()),
            pg_quote_literal(now_iso),
        );
        if client
            .simple_query(fdai_http_runtime::pg_adapter::BEGIN_FINDING_WRITE_SQL)
            .await
            .is_err()
        {
            eprintln!("azure_posture_finding_transaction_begin_failed");
            return (inserted, 0);
        }
        let result = match client.simple_query(&ins_sql).await {
            Ok(result) => result,
            Err(_) => {
                eprintln!("azure_posture_finding_insert_failed");
                return (inserted, 0);
            }
        };
        let finding_id = result
            .rows
            .first()
            .and_then(|row| row.first())
            .and_then(|cell| cell.as_deref())
            .unwrap_or("")
            .to_string();
        if !finding_id.is_empty()
            && crate::agent_runtime::remember_findings(&mut client, &[change(&finding_id)])
                .await
                .is_err()
        {
            eprintln!("azure_posture_finding_judgment_queue_failed");
            return (inserted, 0);
        }
        if client.simple_query("COMMIT").await.is_err() {
            eprintln!("azure_posture_finding_commit_unconfirmed");
            return (inserted, 0);
        }
        if !finding_id.is_empty() {
            inserted += 1;
            existing_open.insert((f.rule_id.clone(), f.resource_ref.clone()), (finding_id, true));
        }
    }

    if defender_complete || policy_complete {
        let active_keys: BTreeSet<(String, String)> = findings
            .iter()
            .map(|f| (f.rule_id.clone(), f.resource_ref.clone()))
            .collect();
        let mut resolved_count = 0usize;
        for ((rule_id, resource_ref), (finding_id, _)) in &existing_open {
            if active_keys.contains(&(rule_id.clone(), resource_ref.clone())) {
                continue;
            }
            let allow_resolve = (defender_complete && rule_id.starts_with("defender."))
                || (policy_complete && rule_id.starts_with("azure-policy."));
            let read = resource_ref.split('/').next().is_some_and(|scope| read_scopes.contains(scope));
            if !allow_resolve || !read {
                continue;
            }
            let res_sql = format!(
                "UPDATE ontology_finding SET state = 'resolved', resolved_at = clock_timestamp() \
                 WHERE state = 'open' AND rule_id = {} AND resource_ref = {} \
                   AND details->>'source_provider' IN ('defender_for_cloud', 'azure_policy')",
                pg_quote_literal(rule_id),
                pg_quote_literal(resource_ref),
            );
            let change = json!({
                "change": "resolved",
                "finding_id": finding_id,
                "rule_id": rule_id,
                "severity": "low",
                "resource_ref": resource_ref,
                "reason": "the_cloud_provider_no_longer_reports_it",
            });
            let resolved = async {
                client.simple_query("BEGIN").await?;
                client.simple_query(&res_sql).await?;
                crate::agent_runtime::remember_findings(&mut client, &[change]).await?;
                client.simple_query("COMMIT").await
            }
            .await;
            if resolved.is_err() {
                eprintln!("azure_posture_finding_resolution_failed");
                return (inserted, 0);
            } else {
                resolved_count += 1;
                if resolved_count >= 2_000 {
                    break;
                }
            }
        }
    }

    let confirmed = confirmed_cves(&mut client, &findings).await;
    let confirmed_count = confirmed.as_ref().map_or(0, BTreeSet::len);
    if let Some(confirmed) = confirmed.filter(|_| !live_cves.is_empty() || defender_complete) {
        let unconfirmed: Vec<&String> =
            live_cves.iter().filter(|cve| !confirmed.contains(*cve)).collect();
        let kv_payload = json!({
            "source": "defender_for_cloud_securityresources",
            "observed_at": now_iso,
            "count": confirmed.len(),
            "cves": confirmed,
            "unconfirmed_cves": unconfirmed,
            "unconfirmed": super::defender_cves::describe_unconfirmed(&unconfirmed, &findings),
        });
        let kv_sql = format!(
            "INSERT INTO state_kv (key, value, updated_at) \
             VALUES ('runtime:cloud-defender-cves:v1', {}::jsonb, NOW()) \
             ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW()",
            pg_quote_literal(&kv_payload.to_string()),
        );
        let _ = client.simple_query(&kv_sql).await;
    }
    let _ = crate::gpu_driver_telemetry_sync::extract_and_persist_defender_gpu_drivers(
        &mut client,
        defender_rows,
        now_iso,
    )
    .await;

    PgWireClient::checkin_pooled(pg_cfg, client).await;
    (inserted, confirmed_count)
}

#[cfg(test)]
mod tests {
    use crate::azure_inventory_observer::part1_resourcetyperule::extract_runtime_version_properties;
use super::*;

    #[test]
    fn every_returned_policy_violation_counts() {
        let rows: Vec<Value> = (0..8_200)
            .map(|n| {
                json!({ "properties": { "complianceState": "NonCompliant", "policyDefinitionName": "p",
                    "resourceId": format!("/subscriptions/s/resourceGroups/rg{n}") } })
            })
            .collect();
        assert_eq!(parse_defender_and_policy_findings(&[], &rows).0.len(), 8_200);
    }

    #[test]
    fn delta_changes_parser_extracts_valid_arm_change_time_and_dedups() {
        let rows = vec![
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-1",
                "changeType": "Update",
                "changeTime": "2026-12-09T01:02:03Z"
            }),
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Compute/virtualMachines/vm-1",
                "changeType": "Update",
                "changeTime": "2026-12-09T01:02:03Z"
            }),
            json!({
                "targetResourceId": "invalid-ref",
                "changeType": "Delete",
                "changeTime": "2026-12-09T01:02:03Z"
            }),
        ];
        let parsed = parse_arg_delta_change_rows(&rows, "2026-12-09T02:00:00Z");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].change_type, "update");
        assert_eq!(parsed[0].change_time_iso, "2026-12-09T01:02:03Z");
    }

    #[test]
    fn deterministic_arg_change_node_id_deduplicates_across_sliding_window_cycles() {
        let ch_a = ParsedArmDeltaChange {
            neutral_resource_id: String::from(
                "scope-ddcc51d93c16973d/resource-group/rg-prod/providers/microsoft.app/containerapps/ca-fdai-operator",
            ),
            scope_prefix: String::from("scope-ddcc51d93c16973d"),
            change_type: String::from("update"),
            change_time_iso: String::from("2026-12-16T01:54:26.527Z"),
            changed_by: Some(String::from("sp-deployer")),
            changed_properties: vec![String::from("properties.provisioningState")],
            lowers_protection: None,
        };
        let ch_replay = ch_a.clone();
        let mut ch_later = ch_a.clone();
        ch_later.change_time_iso = String::from("2026-12-16T01:55:27.968Z");
        let mut ch_delete = ch_a.clone();
        ch_delete.change_type = String::from("delete");

        let id_1 = deterministic_arg_change_node_id(&ch_a);
        let id_2 = deterministic_arg_change_node_id(&ch_replay);
        let id_later = deterministic_arg_change_node_id(&ch_later);
        let id_delete = deterministic_arg_change_node_id(&ch_delete);

        assert!(id_1.starts_with("change:arg:"));
        assert_eq!(id_1, id_2, "replayed ARM change must yield identical node id");
        assert_ne!(id_1, id_later, "distinct change_time_iso must yield distinct id");
        assert_ne!(id_1, id_delete, "distinct change_type must yield distinct id");
    }

    #[test]
    fn arm_delta_alert_builder_flags_deletions_and_security_critical_mutations_only() {
        let changes = vec![
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-01/rg-prod/microsoft.compute/virtualmachines/vm-1"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("update"),
                change_time_iso: String::from("2026-12-13T01:00:00Z"),
                changed_by: None,
                changed_properties: Vec::new(),
                lowers_protection: None,
            },
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-01/rg-prod/microsoft.compute/virtualmachines/vm-2"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("delete"),
                change_time_iso: String::from("2026-12-13T01:01:00Z"),
                changed_by: Some(String::from("operator@example.com")),
                changed_properties: Vec::new(),
                lowers_protection: None,
            },
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-02/rg-sec/microsoft.network/networksecuritygroups/nsg-edge"),
                scope_prefix: String::from("sub-02"),
                change_type: String::from("update"),
                change_time_iso: String::from("2026-12-13T01:02:00Z"),
                changed_by: Some(String::from("netops@example.com")),
                changed_properties: vec![String::from("properties.securityRules")],
                lowers_protection: Some(true),
            },
        ];
        let alerts = build_admin_alerts_from_arg_deltas(&changes, |_| true, &ActiveMutes::default());
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].severity, "critical");
        assert_eq!(alerts[1].severity, "high");
        assert!(alerts.iter().all(|a| a.requires_hil_approval));
    }

    #[test]
    fn delta_changes_parser_does_not_truncate_at_64_for_multi_subscription_bursts() {
        let rows: Vec<Value> = (0..120)
            .map(|i| {
                json!({
                    "targetResourceId": format!(
                        "/subscriptions/00000000-0000-0000-0000-00000000{:04}/resourceGroups/rg-prod/providers/Microsoft.Network/networkSecurityGroups/nsg-{i}",
                        (i % 60) + 1
                    ),
                    "changeType": if i % 5 == 0 { "Delete" } else { "Update" },
                    "changeTime": "2026-12-14T05:00:00Z"
                })
            })
            .collect();
        let (parsed, overflow) =
            parse_arg_delta_change_rows_bounded(&rows, "2026-12-14T05:01:00Z", DEFAULT_ARG_DELTA_MAX_ROWS);
        assert_eq!(overflow, 0);
        assert_eq!(parsed.len(), 120);
        let alerts = build_admin_alerts_from_arg_deltas(&parsed, |_| true, &ActiveMutes::default());
        assert_eq!(alerts.len(), 120);

        let (capped, capped_overflow) =
            parse_arg_delta_change_rows_bounded(&rows, "2026-12-14T05:01:00Z", 100);
        assert_eq!(capped.len(), 100);
        assert_eq!(capped_overflow, 20);
    }

    #[test]
    fn arg_delta_diff_parser_extracts_changed_by_and_lowers_protection() {
        let rows = vec![
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Storage/storageAccounts/st01",
                "changeType": "Update",
                "changeTime": "2026-12-15T11:00:00Z",
                "changedBy": "admin@example.com",
                "changes": {
                    "properties.publicNetworkAccess": { "previousValue": "Disabled", "newValue": "Enabled" }
                }
            }),
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Storage/storageAccounts/st02",
                "changeType": "Update",
                "changeTime": "2026-12-15T11:01:00Z",
                "changedBy": "tagger@example.com",
                "changes": {
                    "tags.env": { "previousValue": "dev", "newValue": "prod" }
                }
            }),
            // Azure writes switches as text.
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Storage/storageAccounts/st03",
                "changeType": "Update",
                "changeTime": "2026-12-15T11:02:00Z",
                "changes": { "properties.allowBlobPublicAccess": { "previousValue": "False", "newValue": "True" } }
            }),
            // A private rule for port 22443 says nothing about the internet or about port 22.
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-a/providers/Microsoft.Network/networkSecurityGroups/nsg-a",
                "changeType": "Update",
                "changeTime": "2026-12-15T11:03:00Z",
                "changes": { "properties.securityRules[0].properties": { "newValue": { "access": "Allow", "destinationPortRange": "22443" } } }
            }),
        ];
        let parsed = parse_arg_delta_change_rows(&rows, "2026-12-15T11:05:00Z");
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].changed_by.as_deref(), Some("admin@example.com"));
        assert_eq!(parsed[0].lowers_protection, Some(true));
        assert_eq!(parsed[1].lowers_protection, None);
        assert_eq!(parsed[2].lowers_protection, Some(true));
        assert_eq!(parsed[3].lowers_protection, None);
    }

    #[test]
    fn ontology_vocabulary_maps_all_25_extended_arm_types_and_extracts_runtime_versions() {
        let extended = [
            ("Microsoft.Resources/deployments", "arm-deployment"),
            ("Microsoft.Compute/restorePointCollections", "compute.restore-point-collection"),
            ("Microsoft.AwsConnector/s3Buckets", "multicloud.s3-bucket"),
            ("Microsoft.AwsConnector/s3BucketPolicies", "multicloud.s3-bucket-policy"),
            ("Microsoft.EventGrid/namespaces", "event-grid-namespace"),
            ("Microsoft.Maps/accounts", "maps-account"),
            ("Microsoft.AzureArcData/sqlServerInstances", "arc-sql-server"),
            ("Microsoft.Devices/provisioningServices", "iot-dps"),
            ("Microsoft.Kusto/clusters", "data-explorer-cluster"),
            ("Microsoft.Network/FrontDoorWebApplicationFirewallPolicies", "network.front-door-waf-policy"),
            ("Microsoft.Network/ApplicationGatewayWebApplicationFirewallPolicies", "network.waf-policy"),
            ("Microsoft.Network/applicationSecurityGroups", "network.asg"),
            ("Microsoft.Compute/locations", "compute.location-metadata"),
            ("Microsoft.RecoveryServices/locations", "backup.location-metadata"),
            ("Microsoft.DigitalTwins/digitalTwinsInstances", "digital-twins-instance"),
            ("Microsoft.HybridConnectivity/publicCloudConnectors", "hybrid.public-cloud-connector"),
            ("Microsoft.Notebooks/notebookProxies", "notebook-proxy"),
            ("Microsoft.Authorization/roleDefinitions", "authorization.role-definition"),
            ("Microsoft.CodeSigning/codeSigningAccounts", "code-signing-account"),
            ("Microsoft.Consumption/budgets", "cost.budget"),
            ("Microsoft.DeviceUpdate/accounts", "iot.device-update-account"),
            ("Microsoft.Fabric/capacities", "fabric-capacity"),
            ("Microsoft.Migrate/migrateProjects", "migration-project"),
            ("Microsoft.Purview/accounts", "data-governance-account"),
            ("Microsoft.VideoIndexer/accounts", "video-indexer-account"),
        ];
        for (arm, expected) in extended {
            assert_eq!(
                resolve_neutral_resource_type(arm, ""),
                expected,
                "expected canonical neutral mapping for {arm}"
            );
        }
        assert!(AUTHORIZATION_RESOURCES_KQL.contains("microsoft.authorization/roledefinitions"));

        let aks_ver = extract_runtime_version_properties(
            "Microsoft.ContainerService/managedClusters",
            &json!({ "currentKubernetesVersion": "1.28.5" }),
        );
        assert!(aks_ver.iter().any(|(k, v)| k == "kubernetes_version" && v == "1.28.5"));
        let st_ver = extract_runtime_version_properties(
            "Microsoft.Storage/storageAccounts",
            &json!({ "minimumTlsVersion": "TLS1_2" }),
        );
        assert!(st_ver.iter().any(|(k, v)| k == "minimum_tls_version" && v == "1.2"));
        let arc_sql_ver = extract_runtime_version_properties(
            "Microsoft.AzureArcData/sqlServerInstances",
            &json!({ "version": "SQL Server 2022" }),
        );
        assert!(arc_sql_ver.iter().any(|(k, v)| k == "sql_server_version" && v == "SQL Server 2022"));
    }

    #[test]
    fn shield_kql_and_defender_policy_roledef_parsers_eliminate_blindspots() {
        use crate::subscription_shield_collector::{
            parse_custom_role_definitions_to_signals, parse_defender_assessments_to_signals,
            parse_policy_noncompliant_to_signals, DEFENDER_ASSESSMENTS_KQL, POLICY_NONCOMPLIANT_KQL,
            SUBSCRIPTION_AUTHORIZATION_KQL, SUBSCRIPTION_DEFENSE_KQL,
        };
        assert!(!SUBSCRIPTION_DEFENSE_KQL.contains("| limit 1000"));
        assert!(!SUBSCRIPTION_DEFENSE_KQL.contains("roledefinitions"));
        assert!(SUBSCRIPTION_DEFENSE_KQL.contains("microsoft.compute/disks"));
        assert!(SUBSCRIPTION_DEFENSE_KQL.contains("microsoft.apimanagement/service"));
        assert!(SUBSCRIPTION_DEFENSE_KQL.contains("microsoft.awsconnector/s3buckets"));
        assert!(SUBSCRIPTION_AUTHORIZATION_KQL.contains("roledefinitions"));
        assert!(DEFENDER_ASSESSMENTS_KQL.contains("securityresources"));
        assert!(POLICY_NONCOMPLIANT_KQL.contains("policyresources"));

        let (def_seen, def_sigs) = parse_defender_assessments_to_signals(
            &json!({
                "data": [{
                    "id": "/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.Security/assessments/a1/subAssessments/s1",
                    "type": "microsoft.security/assessments/subassessments",
                    "name": "cve-sub",
                    "properties": {
                        "displayName": "Vulnerable OpenSSL package",
                        "status": { "code": "Unhealthy", "severity": "High" },
                        "resourceDetails": { "Id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1" },
                        "additionalData": { "cve": ["CVE-2026-0001"] }
                    }
                }]
            }),
            1_700_000_000_000,
        );
        assert!(def_seen);
        assert_eq!(def_sigs.len(), 1);
        assert!(def_sigs[0].detail.contains("CVE-2026-0001"));

        let (pol_seen, pol_sigs) = parse_policy_noncompliant_to_signals(
            &json!({
                "data": [{
                    "id": "/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.PolicyInsights/policyStates/latest",
                    "properties": {
                        "complianceState": "NonCompliant",
                        "resourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Storage/storageAccounts/st01",
                        "policyDefinitionName": "deny-public-blob"
                    }
                }]
            }),
            1_700_000_000_000,
        );
        assert!(pol_seen);
        assert_eq!(pol_sigs.len(), 1);
        assert!(pol_sigs[0].detail.contains("deny-public-blob"));

        let role_sigs = parse_custom_role_definitions_to_signals(
            &json!({
                "data": [{
                    "id": "/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.Authorization/roleDefinitions/r-custom-1",
                    "type": "microsoft.authorization/roledefinitions",
                    "properties": {
                        "type": "CustomRole",
                        "roleName": "Overbroad Custom Admin",
                        "permissions": [{ "actions": ["*"] }]
                    }
                }]
            }),
            1_700_000_000_000,
        );
        assert_eq!(role_sigs.len(), 1);
        assert!(role_sigs[0].detail.contains("Overbroad Custom Admin"));
    }

    #[test]
    fn alert_storm_guard_suppresses_benign_churn_and_coalesces_mass_deletions() {
        let mut changes = vec![
            // Benign Arc SQL heartbeat update -> MUST be suppressed
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-01/rg-arc/microsoft.azurearcdata/sqlserverinstances/sql-arc-01"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("update"),
                change_time_iso: String::from("2026-12-15T12:00:00Z"),
                changed_by: Some(String::from("arc-agent")),
                changed_properties: vec![String::from("properties.status"), String::from("tags.heartbeat")],
                lowers_protection: None,
            },
            // Ephemeral disk benign update -> MUST be suppressed
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-01/rg-vm/microsoft.compute/disks/disk-temp-01"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("update"),
                change_time_iso: String::from("2026-12-15T12:00:01Z"),
                changed_by: None,
                changed_properties: Vec::new(),
                lowers_protection: None,
            },
            // Ephemeral disk flipped to public AllowAll -> MUST still alert immediately
            ParsedArmDeltaChange {
                neutral_resource_id: String::from("sub-01/rg-vm/microsoft.compute/disks/disk-exposed"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("update"),
                change_time_iso: String::from("2026-12-15T12:00:02Z"),
                changed_by: Some(String::from("attacker@example.com")),
                changed_properties: vec![String::from("properties.networkAccessPolicy")],
                lowers_protection: Some(true),
            },
        ];
        // 8 disk deletions in the same subscription -> coalesced into 1 critical burst alert
        for i in 0..8 {
            changes.push(ParsedArmDeltaChange {
                neutral_resource_id: format!("sub-01/rg-vm/microsoft.compute/disks/disk-del-{i}"),
                scope_prefix: String::from("sub-01"),
                change_type: String::from("delete"),
                change_time_iso: String::from("2026-12-15T12:00:10Z"),
                changed_by: Some(String::from("ops@example.com")),
                changed_properties: Vec::new(),
                lowers_protection: None,
            });
        }
        let alerts = build_admin_alerts_from_arg_deltas(&changes, |_| true, &ActiveMutes::default());
        assert_eq!(alerts.len(), 2);
        assert!(alerts.iter().any(|a| a.dedup_key.starts_with("arm-delta-burst:delete:") && a.severity == "critical"));
        assert!(alerts.iter().any(|a| a.dedup_key.contains("disk-exposed") && a.severity == "high"));
    }

    #[test]
    fn phase2_uami_kql_open_world_and_defender_policy_pg_parser_work_end_to_end() {
        use crate::subscription_shield_collector::ARG_RESOURCE_CHANGES_DELTA_KQL;
        assert!(!ARG_RESOURCE_CHANGES_DELTA_KQL.contains("| limit 1000"));

        let defender_rows = vec![json!({
            "id": "/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.Security/assessments/a1/subAssessments/s1",
            "properties": {
                "displayName": "Container image contains CVE-2026-4410",
                "status": { "code": "Unhealthy", "severity": "Critical" },
                "resourceDetails": { "Id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-prod/providers/Microsoft.ContainerRegistry/registries/acr01" },
                "additionalData": { "cve": ["CVE-2026-4410", "CVE-2025-9911"] }
            }
        })];
        let policy_rows = vec![json!({
            "id": "/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.PolicyInsights/policyStates/latest",
            "properties": {
                "complianceState": "NonCompliant",
                "resourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-prod/providers/Microsoft.KeyVault/vaults/kv01",
                "policyDefinitionName": "keyvault-purge-protection-required"
            }
        })];
        let (findings, cves) = parse_defender_and_policy_findings(&defender_rows, &policy_rows);
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].rule_id, "defender.cve.cve-2025-9911");
        assert_eq!(findings[0].severity, "critical");
        assert_eq!(findings[1].rule_id, "azure-policy.keyvault-purge-protection-required");
        assert_eq!(cves, vec![String::from("CVE-2025-9911"), String::from("CVE-2026-4410")]);
    }

    #[test]
    fn a_policy_violation_takes_its_severity_from_the_rule_catalog() {
        let guid = "404c3081-a854-4457-ae30-26a93ef643f9";
        let row = |name: &str| {
            json!({ "properties": {
                "complianceState": "NonCompliant",
                "resourceId": "scope-a/storage-1",
                "policyDefinitionName": name,
            }})
        };
        let (mut findings, _) = parse_defender_and_policy_findings(&[], &[row(guid), row("custom")]);
        let rules = BTreeMap::from([(
            guid.to_string(),
            (String::from("Secure transfer"), String::from("low")),
        )]);
        apply_policy_rules(&mut findings, &rules);
        let rated = |index: usize| (findings[index].severity.as_str(), findings[index].is_rated);
        assert_eq!(rated(0), ("low", true));
        assert!(findings[0].title.ends_with("Secure transfer"));
        // Azure gives no severity, so a rule that nobody rated must not look urgent.
        assert_eq!(rated(1), (UNRATED_POLICY_SEVERITY, false));
    }

    #[test]
    fn azure_policy_titles_prefer_a_readable_name_over_a_guid() {
        let guid = "404c3081-a854-4457-ae30-26a93ef643f9";
        let title = |props: Value| {
            azure_policy_title(&props, props["policyDefinitionName"].as_str().unwrap())
        };
        assert_eq!(
            title(
                json!({ "policyDefinitionName": guid, "policyDefinitionReferenceId": "secureTransferToStorageAccountMonitoring" })
            ),
            "Azure Policy NonCompliant: secureTransferToStorageAccountMonitoring"
        );
        assert_eq!(
            title(
                json!({ "policyDefinitionName": "deny-public-blob", "policyDefinitionReferenceId": "other" })
            ),
            "Azure Policy NonCompliant: deny-public-blob"
        );
        assert_eq!(
            title(json!({ "policyDefinitionName": guid })),
            format!("Azure Policy NonCompliant: {guid}")
        );
        assert_eq!(
            azure_policy_rule_guid(&format!("azure-policy.{}", sanitize_rule_slug(guid))),
            Some(guid)
        );
        assert_eq!(
            azure_policy_rule_guid("azure-policy.deny-public-blob"),
            None
        );
    }

    #[test]
    fn phase3_defender_policy_parser_scales_past_500_rows_and_extracts_subassessment_id_cve() {
        let mut defender_rows = Vec::with_capacity(600);
        for i in 0..600usize {
            defender_rows.push(json!({
                "id": format!("/subscriptions/00000000-0000-0000-0000-000000000001/providers/Microsoft.Security/assessments/a/subAssessments/s{i}"),
                "properties": {
                    "id": format!("CVE-2026-{:04}", 1000 + i),
                    "displayName": "VM OS vulnerability",
                    "status": { "code": "Unhealthy", "severity": "High" },
                    "resourceDetails": { "Id": format!("/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-{i}") }
                }
            }));
        }
        let (findings, cves) = parse_defender_and_policy_findings(&defender_rows, &[]);
        assert_eq!(findings.len(), 600);
        assert_eq!(cves.len(), 600);
        assert!(crate::subscription_shield_collector::SUBSCRIPTION_DEFENSE_KQL
            .contains("microsoft.appconfiguration/configurationstores"));
    }

    #[test]
    fn hardening_detects_gpu_resize_aoai_capacity_and_sku_fingerprint_deltas() {
        // 1. CPU -> GPU VM resize fires Critical admin alert while benign CPU VM update stays 0 FP
        let rows = vec![
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-gpu/providers/Microsoft.Compute/virtualMachines/vm-gpu-resize",
                "changeType": "Update",
                "changeTime": "2026-12-22T01:00:00Z",
                "changedBy": "rogue-spn@example.invalid",
                "changes": {
                    "properties.hardwareProfile.vmSize": {
                        "previousValue": "Standard_D4s_v5",
                        "newValue": "Standard_NC24ads_A100_v4"
                    }
                }
            }),
            json!({
                "targetResourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-prod/deployments/gpt-5",
                "changeType": "Update",
                "changeTime": "2026-12-22T01:01:00Z",
                "changedBy": "rogue-spn@example.invalid",
                "changes": {
                    "sku.capacity": { "previousValue": 10, "newValue": 500 },
                    "sku.name": { "previousValue": "Standard", "newValue": "GlobalStandard" }
                }
            }),
        ];
        let parsed = parse_arg_delta_change_rows(&rows, "2026-12-22T01:02:00Z");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].lowers_protection, Some(true));
        assert_eq!(parsed[1].lowers_protection, Some(true));
        let alerts = build_admin_alerts_from_arg_deltas(&parsed, |_| true, &ActiveMutes::default());
        assert_eq!(alerts.len(), 2);
        assert!(alerts.iter().all(|a| a.severity == "critical"));

        // 2. Inventory fingerprint MUST change when top-level sku.capacity or sku.name changes (AOAI & VMSS GPU)
        let aoai_before = json!({
            "id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-prod/deployments/gpt-5",
            "name": "gpt-5",
            "type": "Microsoft.CognitiveServices/accounts/deployments",
            "location": "koreacentral",
            "resourceGroup": "rg-ai",
            "sku": { "name": "Standard", "capacity": 10 },
            "properties": { "provisioningState": "Succeeded" }
        });
        let aoai_after = json!({
            "id": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg-ai/providers/Microsoft.CognitiveServices/accounts/aoai-prod/deployments/gpt-5",
            "name": "gpt-5",
            "type": "Microsoft.CognitiveServices/accounts/deployments",
            "location": "koreacentral",
            "resourceGroup": "rg-ai",
            "sku": { "name": "GlobalStandard", "capacity": 500 },
            "properties": { "provisioningState": "Succeeded" }
        });
        let (recs_b, _) = project_arg_row(&aoai_before);
        let (recs_a, _) = project_arg_row(&aoai_after);
        assert_ne!(
            recs_b[0].compare_fingerprint, recs_a[0].compare_fingerprint,
            "AOAI SKU/capacity spike MUST change resource fingerprint"
        );
        assert_eq!(
            recs_a[0].compare_fingerprint,
            existing_row_fingerprint(&recs_a[0].envelope_json),
            "existing_row_fingerprint must match projected fingerprint identically"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_stored_policy_severity_follows_the_catalog() {
        crate::test_database::with_test_database(|db| async move {
            db.query("INSERT INTO ontology_resource (id, object_type) VALUES ('scope-a/vm-1', 'Resource')").await;
            db.query(
                "INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) \
                 SELECT rule, 'scope-a/vm-1', 'high', state, now(), jsonb_build_object('source_provider', source) \
                 FROM (VALUES ('p1', 'open', 'azure_policy'), ('p2', 'resolved', 'azure_policy'), \
                              ('p3', 'open', 'defender')) AS f(rule, state, source)",
            )
            .await;
            let findings: Vec<_> = [("p1", "azure_policy"), ("p2", "azure_policy"), ("p3", "defender")]
                .into_iter()
                .map(|(rule, source_provider)| CloudPostureFindingRecord {
                    rule_id: rule.to_string(),
                    resource_ref: String::from("scope-a/vm-1"),
                    severity: String::from("medium"),
                    is_rated: false,
                    source_provider,
                    title: String::from("Azure Policy NonCompliant: Storage accounts should restrict network access"),
                    cve_ids: Vec::new(),
                })
                .collect();
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connect");
            correct_policy_severities(&mut client, &findings).await;
            let stored = db
                .query(
                    "SELECT rule_id, severity, COALESCE(details->>'severity_rated', '-'), \
                            (details ? 'observation')::text \
                     FROM ontology_finding ORDER BY rule_id",
                )
                .await;
            assert_eq!(stored, [["p1", "medium", "false", "true"], ["p2", "high", "-", "false"], ["p3", "high", "-", "false"]]);
        })
        .await;
    }
}

#[cfg(test)]
mod late_tests {
    use super::*;

    #[test]
    fn many_late_changes_are_one_message_and_few_stay_apart() {
        let row = |i: usize| {
            json!({ "changeType": "Update", "changeTime": format!("2026-12-26T0{i}:00:00Z"), "changes": { "properties.securityRules": { "newValue": "x" } },
                "targetResourceId": format!("/subscriptions/s-0000000000/resourceGroups/rg/providers/Microsoft.Network/networkSecurityGroups/n{i}") })
        };
        let late = |count: usize| {
            let rows: Vec<Value> = (0..count).map(row).collect();
            let parsed = parse_arg_delta_change_rows(&rows, "2026-12-27T00:00:00Z");
            calm_late_alerts(build_admin_alerts_from_arg_deltas(&parsed, |_| true, &ActiveMutes::default()))
        };
        assert_eq!(late(3).len(), 3);
        let one = late(9);
        assert_eq!(one.len(), 1);
        assert!(one[0].title.starts_with("9 important"), "{}", one[0].title);
        assert!(one[0].korean.as_ref().is_some_and(|(title, body)| title.contains("9건") && body.contains("n0")));
    }
}
