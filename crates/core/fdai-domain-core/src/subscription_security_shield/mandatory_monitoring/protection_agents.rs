// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Protection and log agents that are taken off a machine (`al-14`). Without them nobody sees what
//! happens on the machine, although no monitoring setting in Azure changed.
//!
//! An extension cannot be read once it is gone, so the names decide that Azure gives its own agents.
//! Defender removes its agent itself when its plan is turned off; `al-17` reports that plan.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use super::activity_log_rules::push_violation;
use super::managed_extensions::is_installed_by_defender;
use super::{MandatoryArmEvent, MandatoryControlFinding, MandatoryPriority};

const DEFENDER_AGENTS: [&str; 2] = ["mde.linux", "mde.windows"];
const AGENTS: [&str; 14] = [
    "azuremonitorlinuxagent",
    "azuremonitorwindowsagent",
    "azuresecuritylinuxagent",
    "azuresecuritywindowsagent",
    "changetracking-linux",
    "changetracking-windows",
    "dependencyagentlinux",
    "dependencyagentwindows",
    "guestattestation",
    "iaasantimalware",
    "microsoftmonitoringagent",
    "networkwatcheragentlinux",
    "networkwatcheragentwindows",
    "omsagentforlinux",
];

/// Whether `operation` removes an extension from a VM, a scale set, or an Azure Arc machine.
#[must_use]
pub fn is_vm_extension_delete(operation: &str) -> bool {
    let op = operation.trim().to_ascii_lowercase();
    op.ends_with("/extensions/delete")
        && ["microsoft.compute/virtualmachines", "microsoft.compute/virtualmachinescalesets", "microsoft.hybridcompute/machines"]
            .iter()
            .any(|machine| op.contains(machine))
}

pub(super) fn judge_removal(ev: &MandatoryArmEvent, out: &mut Vec<MandatoryControlFinding>) {
    let name = ev.resource_id.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let lower = name.to_ascii_lowercase();
    let is_defender_agent = DEFENDER_AGENTS.contains(&lower.as_str());
    if !is_defender_agent && !AGENTS.contains(&lower.as_str()) || is_defender_agent && is_installed_by_defender(ev) {
        return;
    }
    push_violation(
        out,
        "fdai.mon.al-14",
        MandatoryPriority::High,
        false,
        ev,
        format!("Protection or log agent removed from a machine (`{name}`)"),
        format!("서버에서 보호·로그 수집 프로그램(`{name}`)이 제거되었습니다."),
        vec![format!("op={}", ev.operation), format!("agent={name}")],
    );
}

#[cfg(test)]
mod tests {
    use super::super::{evaluate_mandatory_monitoring, MandatoryMonitoringInput, MandatoryMonitoringPolicy, REQ_INSTALLER_APP_ID};
    use super::*;

    const VM: &str = "/subscriptions/sub-1/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm/extensions/";

    fn alerts(operation: &str, name: &str, app: &str) -> usize {
        let mut ev = MandatoryArmEvent {
            operation: operation.into(),
            resource_id: format!("{VM}{name}"),
            caller: "someone@example.invalid".into(),
            status: "Succeeded".into(),
            timestamp_ms: 1_780_272_000_000,
            ..MandatoryArmEvent::default()
        };
        if !app.is_empty() {
            ev.request_scalars.insert(REQ_INSTALLER_APP_ID.into(), app.into());
        }
        let input = MandatoryMonitoringInput { arm_events: vec![ev], now_ms: 1_780_272_000_000, ..MandatoryMonitoringInput::default() };
        let report = evaluate_mandatory_monitoring(&input, &MandatoryMonitoringPolicy::default());
        report.findings.iter().filter(|f| f.control_id == "fdai.mon.al-14").count()
    }

    #[test]
    fn a_removed_agent_is_reported_unless_defender_took_its_own() {
        let op = "Microsoft.Compute/virtualMachines/extensions/delete";
        let defender = "8edd93e1-2103-40b4-bd70-6e34e586362d";
        assert_eq!(alerts(op, "MDE.Linux", ""), 1);
        assert_eq!(alerts(op, "AzureMonitorLinuxAgent", ""), 1);
        assert_eq!(alerts(op, "MDE.Linux", defender), 0, "the plan was turned off");
        assert_eq!(alerts(op, "AzureMonitorLinuxAgent", defender), 1, "not an agent of Defender");
        assert_eq!(alerts(op, "MDE.Linux", "00000000-0000-0000-0000-000000000001"), 1);
        assert_eq!(alerts(op, "CustomScript", ""), 0, "no protection is lost");
        assert_eq!(alerts("Microsoft.HybridCompute/machines/extensions/delete", "MDE.Windows", ""), 1);
        assert_eq!(alerts("Microsoft.Web/sites/extensions/delete", "MDE.Linux", ""), 0);
    }
}
