// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Alerts when one actor gains privilege, removes evidence, and reads credentials within an hour.

use super::collectors::format_iso_utc;
use super::*;
use crate::pantheon_control_loop::incident_promotion::{ATTACK_CHAIN_KIND, DEFENDER_ALERT_KIND, DEFENDER_SIGNAL_KIND};
use fdai_domain_core::subscription_security_shield::mandatory_monitoring::attack_stage_chain::{
    attack_stage_of, find_attack_stage_chains, AttackStageChain, ATTACK_CHAIN_WINDOW_MS,
};

/// The alert category of a finding. A security alert that Defender raised is evidence of its own;
/// it only shares its control with the check that the Defender plans are on.
pub(super) fn alert_kind_of(finding: &MandatoryControlFinding) -> String {
    let service = finding.actor.strip_prefix("azure-monitor:").unwrap_or("").to_ascii_lowercase();
    if finding.control_id != "fdai.mon.ex-11"
        || !(service.contains("security") || service.contains("defender"))
    {
        return finding.control_id.clone();
    }
    String::from(match finding.priority {
        MandatoryPriority::High => DEFENDER_ALERT_KIND,
        MandatoryPriority::Medium => DEFENDER_SIGNAL_KIND,
    })
}

/// The resource of a finding's alert. A Defender alert is compared with the findings of its resource
/// and with the same alert from Event Grid, so it carries the ID that both of them use.
pub(super) fn alert_resource_of(finding: &MandatoryControlFinding) -> String {
    if alert_kind_of(finding) == finding.control_id {
        return finding.target_resource.clone();
    }
    crate::realtime_event_ingress::neutral_resource_id(&finding.target_resource)
}

fn chain_alert(chain: &AttackStageChain) -> OperationalAlertEvent {
    let steps = chain
        .steps
        .iter()
        .map(|(stage, event)| {
            format!("{}: {} on {}", stage.as_str(), event.operation.trim(), event.resource_id.trim())
        })
        .collect::<Vec<_>>()
        .join("; ");
    let first = chain.steps.first().map_or(chain.completed_at_ms, |(_, event)| event.timestamp_ms);
    let digest = digest(
        &SHA256,
        format!("{}|{}|{first}", chain.actor.to_ascii_lowercase(), chain.completed_at_ms).as_bytes(),
    );
    let hex: String = digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    OperationalAlertEvent {
        source: String::from("mandatory_monitoring_observer"),
        alert_kind: String::from(ATTACK_CHAIN_KIND),
        severity: AlertSeverity::Critical,
        subscription_id: chain.subscription_id.clone(),
        // The chain touches several resources, so its place is the subscription.
        resource_id: format!("/subscriptions/{}", chain.subscription_id),
        title: String::from("One actor gained privilege, removed logs, and read credentials"),
        summary: format!("[actor={}; {steps}]", chain.actor),
        recommended_guard: None,
        evidence_digest: format!("sha256:{hex}"),
        observed_at: format_iso_utc(chain.completed_at_ms),
    }
}

impl MandatoryMonitoringObserverState {
    /// Looks for attack chains in the last hour of activity, across polls and webhooks.
    pub(super) async fn emit_attack_chains(&self) {
        let events = self.rolling_arm_events_snapshot().await;
        for chain in find_attack_stage_chains(&events, &self.policy()) {
            let event = chain_alert(&chain);
            let mut log = self.dispatch_log.lock().await;
            if log.knows(&event.evidence_digest) {
                continue;
            }
            // The hour that is looked at moves on, so the same acts make a chain with other first steps.
            let of_actor = events.iter().filter(|e| e.caller.trim().eq_ignore_ascii_case(&chain.actor) && attack_stage_of(&e.operation).is_some());
            let at = of_actor.map(|e| e.timestamp_ms).max().unwrap_or(chain.completed_at_ms);
            let run = format!("attack chain|{}|{}", chain.actor.to_ascii_lowercase(), chain.subscription_id.to_ascii_lowercase());
            if log.goes_on(&run, at, ATTACK_CHAIN_WINDOW_MS.unsigned_abs()) {
                let identity = event.evidence_digest.clone();
                // A person who checked the first one has not seen a later act, but has seen the same acts.
                let mut client = if log.is_later(&run, at) { self.persistence.checkout_client().await } else { None };
                if let Some(client) = client.as_mut() {
                    let is_told = match reopen_security_alert(client, &event, &chain.actor).await {
                        Ok(true) => dispatch_security_alert(Some(client), event, &chain.actor).await.is_ok(),
                        Ok(false) => true,
                        Err(_) => false,
                    };
                    if !is_told {
                        continue;
                    }
                }
                log.first_time(&identity);
                log.note(run, at, false);
                self.save_dispatch_log(&mut log).await;
                continue;
            }
            // The ring still holds the events, so a chain that could not be stored is found again.
            let identity = event.evidence_digest.clone();
            let mut client = self.persistence.checkout_client().await;
            if dispatch_security_alert(client.as_mut(), event, &chain.actor).await.is_ok() {
                log.first_time(&identity);
                log.note(run, at, true);
                self.save_dispatch_log(&mut log).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_contracts::subscription_security::AttackPathSeverity;
    use fdai_domain_core::subscription_security_shield::mandatory_monitoring::MandatoryNotificationChannel;

    fn finding(control: &str, actor: &str, priority: MandatoryPriority) -> MandatoryControlFinding {
        MandatoryControlFinding {
            control_id: control.to_string(),
            priority,
            severity: AttackPathSeverity::High,
            channel: MandatoryNotificationChannel::TeamsOnly,
            direct_azure_alert_sms: false,
            status: MandatoryEvaluationStatus::Violated,
            actor: actor.to_string(),
            source_ip: String::new(),
            target_resource: String::new(),
            subscription_id: String::new(),
            event_time_ms: 0,
            title_en: String::new(),
            title_ko: String::new(),
            evidence: Vec::new(),
            governance_proposal_hint: None,
        }
    }

    #[test]
    fn a_defender_alert_names_its_resource_as_findings_do() {
        let arm = "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/RG/providers/Microsoft.Compute/virtualMachines/vm-1";
        let of = |control: &str, actor: &str| {
            let finding = MandatoryControlFinding {
                target_resource: arm.to_string(),
                ..finding(control, actor, MandatoryPriority::High)
            };
            alert_resource_of(&finding)
        };
        let defender = "azure-monitor:Activity Log - Security";
        assert_eq!(of("fdai.mon.ex-11", defender), crate::azure_inventory_observer::to_neutral_id(arm));
        assert_eq!(of("fdai.mon.al-17", defender), arm);
    }

    #[test]
    fn a_defender_alert_is_not_the_check_that_defender_is_on() {
        let kind = |control: &str, actor: &str, priority| alert_kind_of(&finding(control, actor, priority));
        let defender = "azure-monitor:Activity Log - Security";
        assert_eq!(kind("fdai.mon.ex-11", defender, MandatoryPriority::High), DEFENDER_ALERT_KIND);
        assert_eq!(kind("fdai.mon.ex-11", defender, MandatoryPriority::Medium), DEFENDER_SIGNAL_KIND);
        for (control, actor) in [
            ("fdai.mon.ex-11", "subscription-posture"),
            ("fdai.mon.ex-11", "azure-monitor:Log Alerts V2"),
            ("fdai.mon.al-17", defender),
        ] {
            assert_eq!(kind(control, actor, MandatoryPriority::High), control);
        }
    }
}
