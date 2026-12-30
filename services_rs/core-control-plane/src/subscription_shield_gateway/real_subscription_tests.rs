// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Runs the detection rules of the shield on a real subscription, without a database and without sending
//! anything. Compare the printed counts before and after a change to the rules, to what is read, or to
//! what is stored: a kind that disappears is a missed detection, one that grows is a possible false alarm.
//!
//! `FDAI_SHIELD_REAL_SUBSCRIPTION=<id> cargo test ... -- --ignored real_subscription --nocapture`
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use super::SubscriptionShieldGatewayState;

/// The part of a signal id that names the rule.
fn family(id: &str) -> String {
    id.split(|c: char| c == ':' || c.is_ascii_digit() && !id.starts_with("ext-sig-DET-")).next().unwrap_or(id).chars().take(15).collect()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "reads a real Azure subscription with the credential of this computer"]
async fn real_subscription_signals_and_alerts() -> Result<(), String> {
    // CI runs every ignored test with a database only.
    let Ok(subs) = std::env::var("FDAI_SHIELD_REAL_SUBSCRIPTION") else { return Ok(()) };
    let state = SubscriptionShieldGatewayState::new(Some(String::from("real-subscription")));
    let settings = SubscriptionShieldGatewayState::new(Some(String::from("settings-only")));
    for sub in subs.split(',') {
        let mut told_before = BTreeMap::new();
        let kept = SubscriptionShieldGatewayState::new(Some(String::from("messages")));
        for round in 1..=2 {
            let started = std::time::Instant::now();
            let (bundle, receipt) =
                crate::subscription_shield_collector::collect_subscription_telemetry_live_with_receipt(sub, None, false).await?;
            let seconds = started.elapsed().as_secs();
            println!("== {sub} round {round}: {} signals in {seconds} s, not observed: {:?}", bundle.activity_signals.len(), receipt.blind_spots);
            let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
            for s in &bundle.activity_signals {
                let family = family(&s.signal_id);
                *counts.entry((family, format!("{:?} {}", s.kind, s.anomaly_score_x100))).or_default() += 1;
            }
            for ((family, kind), n) in counts {
                let sample = bundle.activity_signals.iter().find(|s| s.signal_id.starts_with(&family) && kind.starts_with(&format!("{:?}", s.kind))).map(|s| s.detail.chars().take(110).collect::<String>());
                println!("  {n:>5}  {family}  {kind}  {}", sample.unwrap_or_default());
            }
            // The same resources without what the logs told: the rest are findings about settings.
            let mut settings_only = bundle.clone();
            settings_only.activity_signals.retain(|s| s.signal_id.starts_with("defender:") || s.signal_id.starts_with("policy-nc:"));
            let told = |state: &SubscriptionShieldGatewayState, bundle| -> Result<BTreeMap<String, String>, String> {
                let answer = super::evaluate_and_record(state, super::project_azure_inventory_to_snapshot(bundle), None).map_err(String::from)?;
                Ok(answer.assessment.notifications.into_iter().filter(|n| n.should_deliver_now).map(|n| (n.dedup_key, format!("{:?} {}", n.severity, n.title_en))).collect())
            };
            let all = super::evaluate_and_record(
                &kept,
                super::project_azure_inventory_to_snapshot(&bundle),
                None,
            )
            .map_err(String::from)?;
            let sent = super::outgoing_alerts::messages(
                &mut told_before,
                sub,
                &all.assessment.notifications,
                &bundle.activity_signals,
                bundle.observed_at_ms,
            );
            println!("  messages sent: {} of {} findings", sent.len(), all.assessment.notifications.len());
            for m in &sent {
                println!("    {} {} || {}", m.severity, m.title, m.body.chars().take(420).collect::<String>());
            }
            let known = told(&settings, &settings_only)?;
            let alerts = told(&state, &bundle)?;
            println!("  alerts: {} from settings only, {} with the logs. New with the logs:", known.len(), alerts.len());
            for (key, title) in alerts.iter().filter(|(k, _)| !known.contains_key(*k)) {
                println!("    {title} | {key}");
            }
        }
    }
    Ok(())
}
