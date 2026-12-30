// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Records the use of a decoy as an operational alert. Nobody has a legitimate reason to use one,
//! so this is the only single signal of the shield that may open an incident by itself.

use super::*;
use crate::mandatory_monitoring_observer::collectors::format_iso_utc;
use crate::operational_alert_dispatcher::{
    dispatch_security_alert, AlertSeverity, OperationalAlertEvent,
};
use crate::pantheon_control_loop::incident_promotion::HONEYTOKEN_KIND;
use fdai_contracts::subscription_security::ActivitySignalKind;

/// Alerts that one evaluation raises.
const MAX_ALERTS: usize = 16;

fn decoy_alert(subscription_id: &str, signal: &SecurityActivitySignal) -> OperationalAlertEvent {
    OperationalAlertEvent {
        source: String::from("subscription_shield"),
        alert_kind: String::from(HONEYTOKEN_KIND),
        severity: AlertSeverity::Critical,
        subscription_id: subscription_id.to_string(),
        resource_id: signal.target_node_id.clone(),
        title: String::from("A decoy credential or address was used"),
        summary: format!("[actor={}; {}]", signal.actor_id, signal.detail),
        recommended_guard: None,
        evidence_digest: format!("{}|{}", signal.target_node_id, signal.event_time_ms),
        // Evaluations repeat old signals, so the alert carries the time of the act itself.
        observed_at: format_iso_utc(signal.event_time_ms),
    }
}

/// Stores an alert for each decoy that the signals report. Does nothing outside a runtime.
pub(super) fn raise(subscription_id: &str, signals: &[SecurityActivitySignal]) {
    if crate::rule_switches::switched_off().contains("AP-13") {
        return;
    }
    let used: Vec<_> = signals
        .iter()
        .filter(|signal| signal.kind == ActivitySignalKind::CanaryHoneytokenTouched)
        .take(MAX_ALERTS)
        .map(|signal| (decoy_alert(subscription_id, signal), signal.actor_id.clone()))
        .collect();
    if used.is_empty() || tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    tokio::spawn(async move {
        for (alert, actor) in used {
            let _ = dispatch_security_alert(None, alert, &actor).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoy_alert_names_the_act_and_its_own_time() {
        let signal = SecurityActivitySignal {
            signal_id: String::from("decoy-1"),
            event_time_ms: 1_700_000_000_000,
            actor_id: String::from("198.51.100.7"),
            target_node_id: String::from("app-01"),
            kind: ActivitySignalKind::CanaryHoneytokenTouched,
            anomaly_score_x100: 999,
            detail: String::from("decoy address"),
        };
        let alert = decoy_alert("sub-a", &signal);
        assert_eq!(alert.alert_kind, HONEYTOKEN_KIND);
        assert!(alert.observed_at.starts_with("2023-11-14T22:13:20"));
        assert!(alert.summary.contains("actor=198.51.100.7"));
    }
}
