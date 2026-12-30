// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Finds out who installed a VM extension and what it is, so that `al-07` can tell the agents that
//! AKS and Defender put on every machine from remote execution. What cannot be confirmed is reported.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::time::Duration;

use fdai_domain_core::subscription_security_shield::mandatory_monitoring::{
    activity_took_effect, is_aks_cluster_id, is_managed_extension_install, may_be_managed_extension_install, MandatoryArmEvent,
    REQ_EXTENSION_PUBLISHER, REQ_EXTENSION_TYPE, REQ_INSTALLER_APP_ID, REQ_INSTALLER_RESOURCE,
};
use fdai_http_runtime::serde_json::{self, Value};
use futures_util::stream::{self, StreamExt as _};

use super::activity_log_direct::{encode, text};
use super::lanes::{bounded, LaneRun, ARM_CONCURRENCY};
use super::telemetry_source::MandatoryTelemetrySource;
use super::webhook_and_enricher::parse_azure_common_alert_schema;
use super::{arm_event_hash, MandatoryMonitoringObserverState};

/// Row columns with the installer, next to the values of the request.
pub(crate) const APP_ID_COLUMN: &str = "InstallerAppId";
pub(crate) const RESOURCE_COLUMN: &str = "InstallerResource";
/// Installations confirmed per cycle, the newest first. A new cluster brings a few per node pool.
const MAX_INSTALL_READS: usize = 40;
/// An alert waits this long for each answer before it is reported as it is.
const ALERT_READ: Duration = Duration::from_secs(10);
const COMPUTE_API: &str = "2023-09-01";
const ARC_API: &str = "2022-12-27";
const GROUP_API: &str = "2021-04-01";
const CLUSTER_API: &str = "2023-10-01";

/// The installer from the token claims that Azure recorded. A token of a person names no installer,
/// even when it was issued to one of Microsoft's applications.
pub(crate) fn installer_columns(claims: &Value) -> Vec<(&'static str, String)> {
    let parsed;
    // The alert payload carries the claims as text, the Activity Log as an object.
    let claims = match claims {
        Value::String(raw) => {
            parsed = serde_json::from_str(raw).unwrap_or(Value::Null);
            &parsed
        }
        other => other,
    };
    if !text(claims, "/idtyp").eq_ignore_ascii_case("app") {
        return Vec::new();
    }
    [(APP_ID_COLUMN, text(claims, "/appid")), (RESOURCE_COLUMN, text(claims, "/xms_mirid"))]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

/// Keeps the installer of an extension write; only an identity that AKS can use counts as a resource.
pub(crate) fn put_installer(scalars: &mut BTreeMap<String, String>, app_id: &str, resource: &str) {
    if !app_id.is_empty() {
        scalars.insert(String::from(REQ_INSTALLER_APP_ID), app_id.to_string());
    }
    if is_aks_cluster_id(resource) || is_user_identity(resource) {
        scalars.insert(String::from(REQ_INSTALLER_RESOURCE), resource.to_string());
    }
}

fn is_user_identity(id: &str) -> bool {
    id.to_ascii_lowercase().contains("/providers/microsoft.managedidentity/userassignedidentities/")
}

fn path_of(id: &str, version: &str) -> Option<String> {
    let id = id.trim().trim_end_matches('/');
    let safe = id.to_ascii_lowercase().starts_with("/subscriptions/") && !id.contains("..");
    let path: Vec<String> = id.split('/').map(encode).collect();
    safe.then(|| format!("{}?api-version={version}", path.join("/")))
}

async fn get(src: &dyn MandatoryTelemetrySource, per_call: Duration, id: &str, version: &str) -> Option<Value> {
    let path = path_of(id, version)?;
    bounded(per_call, src.arm_get(&path)).await.ok()
}

/// The cluster that owns the machines of this resource group and runs as `identity`. The cluster names
/// both itself, so a group that only claims to belong to a cluster does not pass.
async fn cluster_of(src: &dyn MandatoryTelemetrySource, per_call: Duration, machine: &str, identity: &str) -> Option<String> {
    let parts: Vec<&str> = machine.split('/').collect();
    let group = parts.get(..5)?.join("/");
    let cluster = text(&get(src, per_call, &group, GROUP_API).await?, "/managedBy");
    if !is_aks_cluster_id(&cluster) {
        return None;
    }
    let body = get(src, per_call, &cluster, CLUSTER_API).await?;
    let runs_as = body.pointer("/identity/userAssignedIdentities")?.as_object()?;
    let owns = text(&body, "/properties/nodeResourceGroup").eq_ignore_ascii_case(parts[4]);
    (owns && runs_as.keys().any(|id| id.eq_ignore_ascii_case(identity))).then_some(cluster)
}

/// What the machine and the cluster say about one installation. Empty when they could not be read.
async fn facts_of(src: &dyn MandatoryTelemetrySource, per_call: Duration, ev: &MandatoryArmEvent) -> Vec<(&'static str, String)> {
    let arc = ev.operation.to_ascii_lowercase().contains("microsoft.hybridcompute/");
    let Some(extension) = get(src, per_call, &ev.resource_id, if arc { ARC_API } else { COMPUTE_API }).await else {
        return Vec::new();
    };
    let mut facts = vec![
        (REQ_EXTENSION_PUBLISHER, text(&extension, "/properties/publisher")),
        (REQ_EXTENSION_TYPE, text(&extension, "/properties/type")),
    ];
    if let Some(identity) = ev.request_scalars.get(REQ_INSTALLER_RESOURCE).filter(|id| is_user_identity(id)) {
        if let Some(cluster) = cluster_of(src, per_call, &ev.resource_id, identity).await {
            facts.push((REQ_INSTALLER_RESOURCE, cluster));
        }
    }
    facts.retain(|(_, value)| !value.is_empty());
    facts
}

fn waits(ev: &MandatoryArmEvent) -> bool {
    activity_took_effect(&ev.status) && may_be_managed_extension_install(ev)
}

/// Reads the extension of one write, for an alert that arrives on its own.
pub(crate) async fn confirm_install(src: &dyn MandatoryTelemetrySource, per_call: Duration, ev: &mut MandatoryArmEvent) {
    if waits(ev) {
        for (key, value) in facts_of(src, per_call, ev).await {
            ev.request_scalars.insert(key.to_string(), value);
        }
    }
}

impl MandatoryMonitoringObserverState {
    /// The extension write of an Azure Monitor alert when Azure itself installed the extension.
    pub(crate) async fn managed_install_in(&self, payload: &Value, now_ms: i64) -> Option<MandatoryArmEvent> {
        if text(payload, "/data/essentials/monitorCondition").eq_ignore_ascii_case("resolved") {
            return None;
        }
        let mut ev = parse_azure_common_alert_schema(payload, now_ms)?;
        confirm_install(self.telemetry_source.as_deref()?, ALERT_READ, &mut ev).await;
        is_managed_extension_install(&ev).then_some(ev)
    }

    /// Reads the extensions whose installer may be Azure itself. A failed read changes nothing, so the
    /// installation is reported.
    pub(crate) async fn read_installed_extensions(
        &self,
        src: &dyn MandatoryTelemetrySource,
        run: &LaneRun,
        events: &mut [MandatoryArmEvent],
    ) {
        let mut waiting: Vec<usize> = {
            let seen = self.seen_events.read().await;
            (0..events.len()).filter(|&i| waits(&events[i]) && !seen.contains_key(&arm_event_hash(&events[i]))).collect()
        };
        waiting.sort_by_key(|&i| std::cmp::Reverse(events[i].timestamp_ms));
        waiting.truncate(MAX_INSTALL_READS);
        let per_call = run.per_call;
        let copies: Vec<(usize, MandatoryArmEvent)> = waiting.into_iter().map(|i| (i, events[i].clone())).collect();
        let read: Vec<(usize, MandatoryArmEvent)> = stream::iter(copies)
            .map(|(i, mut ev)| async move {
                confirm_install(src, per_call, &mut ev).await;
                (i, ev)
            })
            .buffer_unordered(ARM_CONCURRENCY)
            .collect()
            .await;
        for (i, ev) in read {
            events[i] = ev;
        }
    }
}

#[cfg(test)]
#[path = "extension_installs_tests.rs"]
mod tests;
