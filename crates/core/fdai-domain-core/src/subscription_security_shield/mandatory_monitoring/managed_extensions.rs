// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! VM extensions that Azure itself installs (`al-07`). AKS and Defender for Servers put their agent on
//! every machine, which is not remote execution by a person.
//!
//! The name of an extension is free text, so it proves nothing. An installation is Azure's own only
//! when two facts agree that the installer cannot choose: the identity in the token that Azure
//! recorded, and the publisher and type of the installed extension. Anything else is reported.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::activity_log_rules::{is_vm_extension_write, resolve_sub};
use super::extended_control_rules::request_scalar;
use super::MandatoryArmEvent;

/// Application ID of the installer, set only when the token belonged to an application, not a person.
pub const REQ_INSTALLER_APP_ID: &str = "installer_app_id";
/// Azure resource whose managed identity installed the extension.
pub const REQ_INSTALLER_RESOURCE: &str = "installer_resource";
/// Publisher and type of the extension, read from the machine.
pub const REQ_EXTENSION_PUBLISHER: &str = "extension_publisher";
pub const REQ_EXTENSION_TYPE: &str = "extension_type";

/// Microsoft's own application behind Defender for Cloud; the same in every tenant.
const DEFENDER_APP_ID: &str = "8edd93e1-2103-40b4-bd70-6e34e586362d";
/// Microsoft's own application behind Application Insights smart detection; the same in every tenant.
const SMART_ALERTS_APP_ID: &str = "3af5a1e8-2459-45cb-8683-bcd6cccbcc13";
const SMART_DETECTION_GROUP: &str = "Application Insights Smart Detection";
/// "Microsoft Defender for Databases", which carries out what the plan of the subscription says.
const DATABASE_DEFENDER_APP_ID: &str = "4bf1d72f-eee1-495f-b12c-2e60a0cc3a5a";
const DEFENDER_PUBLISHER: &str = "microsoft.azure.azuredefenderforservers";
const DEFENDER_TYPES: [&str; 2] = ["mde.linux", "mde.windows"];
const AKS_PUBLISHER: &str = "microsoft.aks";
const AKS_TYPE_PREFIX: &str = "compute.aks.";

/// Whether `resource_id` is an AKS cluster itself, not something below it.
#[must_use]
pub fn is_aks_cluster_id(resource_id: &str) -> bool {
    let id = resource_id.trim().trim_end_matches('/').to_ascii_lowercase();
    let parts: Vec<&str> = id.split('/').collect();
    matches!(
        parts.as_slice(),
        ["", "subscriptions", _, "resourcegroups", _, "providers", "microsoft.containerservice", "managedclusters", name]
            if !name.is_empty()
    )
}

/// Whether the identity alone could belong to Azure's own installer, so that reading the extension is
/// worth a call.
#[must_use]
pub fn may_be_managed_extension_install(ev: &MandatoryArmEvent) -> bool {
    is_vm_extension_write(&ev.operation)
        && (is_defender(ev) || request_scalar(ev, REQ_INSTALLER_RESOURCE).is_some())
}

/// Whether the token belonged to Defender for Cloud itself.
pub(super) fn is_installed_by_defender(ev: &MandatoryArmEvent) -> bool {
    is_defender(ev)
}

/// Whether Defender itself changed the protection of a resource because its plan changed.
pub(super) fn is_changed_by_defender(ev: &MandatoryArmEvent) -> bool {
    is_defender(ev) || request_scalar(ev, REQ_INSTALLER_APP_ID).is_some_and(|id| id.eq_ignore_ascii_case(DATABASE_DEFENDER_APP_ID))
}

/// Whether Azure made its own action group, which it adds with every Application Insights resource. Its
/// token names the installer, and the group has the one name that Azure gives it.
pub(super) fn is_smart_detection_group(ev: &MandatoryArmEvent) -> bool {
    ev.operation.trim().eq_ignore_ascii_case("microsoft.insights/actiongroups/write")
        && request_scalar(ev, REQ_INSTALLER_APP_ID).is_some_and(|id| id.eq_ignore_ascii_case(SMART_ALERTS_APP_ID))
        && resource_name(ev).eq_ignore_ascii_case(SMART_DETECTION_GROUP)
}

fn resource_name(ev: &MandatoryArmEvent) -> &str {
    ev.resource_id.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

/// Writes and deletions whose installer decides, so the collectors keep who it was.
#[must_use]
pub fn keeps_installer(operation: &str) -> bool {
    is_vm_extension_write(operation)
        || super::protection_agents::is_vm_extension_delete(operation)
        || super::extended_control_rules::is_resource_protection_write(operation)
        || operation.trim().eq_ignore_ascii_case("microsoft.insights/actiongroups/write")
}

fn is_defender(ev: &MandatoryArmEvent) -> bool {
    request_scalar(ev, REQ_INSTALLER_APP_ID).is_some_and(|id| id.eq_ignore_ascii_case(DEFENDER_APP_ID))
}

/// Whether Azure installed its own agent: both the installer and the publisher are confirmed.
#[must_use]
pub fn is_managed_extension_install(ev: &MandatoryArmEvent) -> bool {
    if !may_be_managed_extension_install(ev) {
        return false;
    }
    let lower = |key| request_scalar(ev, key).unwrap_or_default().to_ascii_lowercase();
    let (publisher, kind) = (lower(REQ_EXTENSION_PUBLISHER), lower(REQ_EXTENSION_TYPE));
    if is_defender(ev) {
        return publisher == DEFENDER_PUBLISHER && DEFENDER_TYPES.contains(&kind.as_str());
    }
    let cluster = lower(REQ_INSTALLER_RESOURCE);
    is_aks_cluster_id(&cluster)
        && cluster.split('/').nth(2) == Some(resolve_sub(ev).to_ascii_lowercase().as_str())
        && publisher == AKS_PUBLISHER
        && kind.starts_with(AKS_TYPE_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::super::{
        evaluate_mandatory_monitoring, MandatoryEvaluationStatus, MandatoryMonitoringInput, MandatoryMonitoringPolicy,
    };
    use super::*;

    const CLUSTER: &str = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.ContainerService/managedClusters/one";
    const DEFENDER: (&str, &str) = (REQ_INSTALLER_APP_ID, DEFENDER_APP_ID);
    const AKS: (&str, &str) = (REQ_INSTALLER_RESOURCE, CLUSTER);
    const MDE: [(&str, &str); 2] =
        [(REQ_EXTENSION_PUBLISHER, "Microsoft.Azure.AzureDefenderForServers"), (REQ_EXTENSION_TYPE, "MDE.Linux")];
    const NODE: [(&str, &str); 2] =
        [(REQ_EXTENSION_PUBLISHER, "Microsoft.AKS"), (REQ_EXTENSION_TYPE, "Compute.AKS.Linux.AKSNode")];
    const SCRIPT: [(&str, &str); 2] =
        [(REQ_EXTENSION_PUBLISHER, "Microsoft.Azure.Extensions"), (REQ_EXTENSION_TYPE, "CustomScript")];

    fn alerts(operation: &str, name: &str, facts: &[(&str, &str)]) -> bool {
        let ev = MandatoryArmEvent {
            timestamp_ms: 1_790_000_000_000,
            subscription_id: String::from("sub-1"),
            caller: String::from("caller-1"),
            operation: operation.to_string(),
            resource_id: format!("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm/extensions/{name}"),
            status: String::from("Succeeded"),
            request_scalars: facts.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..MandatoryArmEvent::default()
        };
        let input = MandatoryMonitoringInput { now_ms: ev.timestamp_ms, arm_events: vec![ev], ..Default::default() };
        evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default()).control_statuses["fdai.mon.al-07"]
            == MandatoryEvaluationStatus::Violated
    }

    #[test]
    fn only_a_confirmed_installer_with_its_own_extension_is_left_out() {
        for op in [
            "Microsoft.Compute/virtualMachines/extensions/write",
            "Microsoft.Compute/virtualMachineScaleSets/extensions/write",
            "Microsoft.Compute/virtualMachineScaleSets/virtualMachines/extensions/write",
            "Microsoft.HybridCompute/machines/extensions/write",
        ] {
            assert!(!alerts(op, "MDE.Linux", &[DEFENDER, MDE[0], MDE[1]]), "{op}");
            assert!(!alerts(op, "AKSLinuxExtension", &[AKS, NODE[0], NODE[1]]), "{op}");
            assert!(alerts(op, "MDE.Linux", &[]), "{op}: the name proves nothing");
        }
        let op = "Microsoft.Compute/virtualMachines/extensions/write";
        let other_cluster = CLUSTER.replace("sub-1", "sub-2");
        let below = format!("{CLUSTER}/agentPools/a");
        let vm = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/jump";
        for (why, facts) in [
            ("somebody else installs the real agent", vec![MDE[0], MDE[1]]),
            ("another application", vec![(REQ_INSTALLER_APP_ID, "11111111-1111-1111-1111-111111111111"), MDE[0], MDE[1]]),
            ("a script installed as Defender", vec![DEFENDER, SCRIPT[0], SCRIPT[1]]),
            ("the type of Defender under another publisher", vec![DEFENDER, SCRIPT[0], MDE[1]]),
            ("the extension could not be read", vec![DEFENDER]),
            ("the extension could not be read", vec![AKS]),
            ("a script installed by the cluster", vec![AKS, SCRIPT[0], SCRIPT[1]]),
            ("the agent of the other installer", vec![AKS, MDE[0], MDE[1]]),
            ("the agent of the other installer", vec![DEFENDER, NODE[0], NODE[1]]),
            ("a machine with an identity", vec![(REQ_INSTALLER_RESOURCE, vm), NODE[0], NODE[1]]),
            ("a cluster of another subscription", vec![(REQ_INSTALLER_RESOURCE, &other_cluster), NODE[0], NODE[1]]),
            ("not the cluster itself", vec![(REQ_INSTALLER_RESOURCE, &below), NODE[0], NODE[1]]),
        ] {
            assert!(alerts(op, "MDE.Linux", &facts), "{why}");
        }
        let run = "Microsoft.Compute/virtualMachines/runCommand/action";
        assert!(alerts(run, "MDE.Linux", &[DEFENDER, MDE[0], MDE[1]]), "a command is never an installation");
    }

    #[test]
    fn azures_own_action_group_is_no_change_of_monitoring() {
        let alerts = |app: &str, name: &str, operation: &str, on: bool| {
            let mut ev = MandatoryArmEvent {
                operation: operation.into(),
                resource_id: format!("/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Insights/actionGroups/{name}"),
                caller: "caller".into(),
                status: "Succeeded".into(),
                timestamp_ms: 1_780_272_000_000,
                is_enabled_after: Some(on),
                ..MandatoryArmEvent::default()
            };
            ev.request_scalars.insert(REQ_INSTALLER_APP_ID.into(), app.into());
            let input = MandatoryMonitoringInput { arm_events: vec![ev], now_ms: 1_780_272_000_000, ..Default::default() };
            let report = evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default());
            report.findings.iter().any(|f| f.control_id == "fdai.mon.al-14" && f.status == MandatoryEvaluationStatus::Violated)
        };
        let write = "Microsoft.Insights/actionGroups/write";
        assert!(!alerts(SMART_ALERTS_APP_ID, SMART_DETECTION_GROUP, write, true));
        assert!(alerts(SMART_ALERTS_APP_ID, SMART_DETECTION_GROUP, write, false), "turned off");
        assert!(alerts(SMART_ALERTS_APP_ID, "ops-team", write, true), "another group");
        assert!(alerts("00000000-0000-0000-0000-000000000001", SMART_DETECTION_GROUP, write, true), "the name proves nothing");
        assert!(alerts(SMART_ALERTS_APP_ID, SMART_DETECTION_GROUP, "Microsoft.Insights/actionGroups/delete", true));
    }
}
