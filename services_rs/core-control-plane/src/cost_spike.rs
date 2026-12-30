// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Tells when the cost of a day is far beyond the days before, for a subscription as a whole or for one service.
//!
//! It uses the days that Cost Management reports with every read, so nothing more is stored. Azure needs two days
//! until the cost of a day is complete.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_http_runtime::pg_adapter::{pg_quote_literal, PgWireClient};

use crate::cost_collection::{ScopeCosts, COMPLETE_AFTER_DAYS};
use crate::observation_campaign_collectors::{sha256_hex, utc_date_days_ago_iso};
use crate::operational_alert_dispatcher::{
    dispatch_conditional_alert, resolve_open_alerts, AlertSeverity, OperationalAlertEvent,
};

const SOURCE: &str = "cost_collection";
const ALERT_KIND: &str = "cost_anomaly_spike";
/// Days that make up what is usual.
const USUAL_DAYS: usize = 14;
/// Days that are judged to find out when a growth began.
const JUDGED_DAYS: usize = 14;
const MAX_NAMED: usize = 3;

#[derive(Debug, PartialEq)]
struct Spike {
    currency: String,
    usual: f64,
    now: f64,
    /// Services with the largest increase.
    services: Vec<(String, f64)>,
    /// How many judged days ago it began; zero is the newest complete day.
    began: usize,
}

/// A growth below this is not worth a message, about 30 US dollars a day.
fn worth_telling(currency: &str) -> f64 {
    match currency {
        "KRW" => 40_000.0,
        "JPY" => 4_500.0,
        "INR" => 2_500.0,
        _ => 30.0,
    }
}

fn median(days: &[f64]) -> f64 {
    let mut days = days.to_vec();
    days.sort_by(f64::total_cmp);
    let middle = days.len() / 2;
    match days.len() {
        0 => 0.0,
        n if n % 2 == 1 => days[middle],
        _ => (days[middle - 1] + days[middle]) / 2.0,
    }
}

/// The usual and the present cost, when the day `at` stands out. `costs` starts with the newest day.
fn stands_out(costs: &[f64], at: usize, worth: f64) -> Option<(f64, f64)> {
    let before = costs.get(at + 1..at + 1 + USUAL_DAYS)?;
    let (now, usual) = (costs[at], median(before));
    // A peak that comes every week has a second one within two weeks.
    // The days just before belong to the same growth.
    let is_as_high = |cost: &&f64| **cost * 1.1 >= now;
    let reached_before = before.iter().skip_while(is_as_high).filter(is_as_high).count();
    (now >= usual * 1.5 && now - usual >= worth && reached_before < 2).then_some((usual, now))
}

/// `days` starts with the newest complete day.
fn judge(costs: &ScopeCosts, days: &[String]) -> Vec<Spike> {
    let mut by_currency: BTreeMap<&str, BTreeMap<&str, Vec<f64>>> = BTreeMap::new();
    for row in &costs.services {
        let Some(at) = days.iter().position(|day| *day == row.day) else {
            continue;
        };
        // A day without a row cost nothing.
        let service = by_currency.entry(&row.currency).or_default().entry(&row.service).or_insert_with(|| vec![0.0; days.len()]);
        service[at] += row.amount;
    }
    let mut spikes = Vec::new();
    for (currency, services) in by_currency {
        let worth = worth_telling(currency);
        let total: Vec<f64> = (0..days.len()).map(|at| services.values().map(|service| service[at]).sum()).collect();
        // A new service can grow a lot without moving the total of a large subscription.
        let is_spike = |at: usize| {
            stands_out(&total, at, worth).is_some() || services.values().any(|service| stands_out(service, at, worth).is_some())
        };
        if !is_spike(0) {
            continue;
        }
        let began = (1..JUDGED_DAYS).take_while(|at| is_spike(*at)).last().unwrap_or(0);
        let usual_of = |of: &[f64]| median(of.get(began + 1..began + 1 + USUAL_DAYS).unwrap_or_default());
        let mut grown: Vec<(String, f64)> =
            services.iter().map(|(name, service)| ((*name).to_string(), service[0] - usual_of(service))).collect();
        grown.sort_by(|a, b| b.1.total_cmp(&a.1));
        grown.retain(|(_, more)| *more > 0.0);
        grown.truncate(MAX_NAMED);
        spikes.push(Spike { currency: currency.to_string(), usual: usual_of(&total), now: total[0], services: grown, began });
    }
    spikes
}

fn alert(costs: &ScopeCosts, spike: &Spike, digest: String, days: &[String]) -> OperationalAlertEvent {
    let money = |amount: f64| format!("{amount:.0} {}", spike.currency);
    let services: Vec<String> = spike.services.iter().map(|(name, more)| format!("{name} +{}", money(*more))).collect();
    let is_grave = spike.now >= spike.usual * 2.0 && spike.now - spike.usual >= 4.0 * worth_telling(&spike.currency);
    OperationalAlertEvent {
        source: String::from(SOURCE),
        alert_kind: String::from(ALERT_KIND),
        severity: if is_grave { AlertSeverity::High } else { AlertSeverity::Medium },
        subscription_id: costs.subscription_id.clone(),
        resource_id: format!("/subscriptions/{}", costs.subscription_id),
        title: format!("Daily cost rose from {} to {}", money(spike.usual), money(spike.now)),
        summary: format!(
            "{} 하루 비용이 {}입니다. 평소에는 {}입니다. 많이 늘어난 서비스: {}. Azure는 하루 비용을 이틀 뒤에 확정합니다.",
            days[0],
            money(spike.now),
            money(spike.usual),
            services.join(", ")
        ),
        recommended_guard: None,
        evidence_digest: digest,
        observed_at: fdai_http_runtime::format_utc_rfc3339_now(),
    }
}

/// Raises one alert for a growth, not one for each day that it lasts, and ends it when the cost is usual again.
pub(crate) async fn watch(client: &mut PgWireClient, costs: &ScopeCosts) -> Result<(), String> {
    let days: Vec<String> = (0..(JUDGED_DAYS + USUAL_DAYS) as u64)
        .map(|ago| utc_date_days_ago_iso(COMPLETE_AFTER_DAYS + ago)[..10].to_string())
        .collect();
    let scope = format!("cost-spike:{}:", &sha256_hex(costs.subscription_id.as_bytes())[..16]);
    let mut current = Vec::new();
    for spike in judge(costs, &days) {
        let digest = format!("{scope}{}:{}", spike.currency, days[spike.began]);
        let known = client
            .simple_query(&format!(
                "SELECT 1 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%' AND value->>'evidence_digest' = {} LIMIT 1",
                pg_quote_literal(&digest)
            ))
            .await?;
        if known.rows.is_empty() {
            dispatch_conditional_alert(Some(client), alert(costs, &spike, digest.clone(), &days), &spike.currency).await;
        }
        current.push(digest);
    }
    resolve_open_alerts(client, SOURCE, ALERT_KIND, |_, digest| {
        digest.starts_with(&scope) && !current.iter().any(|now| now == digest)
    })
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cost_collection::CostRow;

    fn days() -> Vec<String> {
        (0..JUDGED_DAYS + USUAL_DAYS).map(|ago| format!("day-{ago}")).collect()
    }

    /// `newest_first` is followed by `usual` for every older day.
    fn costs(services: &[(&str, &[f64], f64)]) -> ScopeCosts {
        let mut out = ScopeCosts { subscription_id: String::from("sub"), ..ScopeCosts::default() };
        for (service, newest_first, usual) in services {
            for (ago, day) in days().into_iter().enumerate() {
                let amount = newest_first.get(ago).copied().unwrap_or(*usual);
                if amount > 0.0 {
                    out.services.push(CostRow {
                        day,
                        service: (*service).to_string(),
                        resource_arm_id: String::new(),
                        currency: String::from("USD"),
                        amount,
                    });
                }
            }
        }
        out
    }

    #[test]
    fn a_growth_is_one_spike_with_the_day_it_began() {
        let found = judge(&costs(&[("Virtual Machines", &[300.0, 310.0, 290.0], 100.0), ("Storage", &[], 10.0)]), &days());
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].usual, found[0].now, found[0].began), (110.0, 310.0, 2));
        assert_eq!(found[0].services, [(String::from("Virtual Machines"), 200.0)]);
        let event = alert(&costs(&[]), &found[0], String::new(), &days());
        assert_eq!(event.severity, AlertSeverity::High);
        assert!(event.summary.contains("310 USD") && event.summary.contains("Virtual Machines +200 USD"), "{}", event.summary);
    }

    #[test]
    fn a_new_service_is_found_beside_a_large_total() {
        let found = judge(&costs(&[("Virtual Machines", &[], 2_000.0), ("Azure OpenAI", &[90.0], 0.0)]), &days());
        assert_eq!(found[0].services, [(String::from("Azure OpenAI"), 90.0)]);
    }

    #[test]
    fn small_usual_and_weekly_changes_are_quiet() {
        assert!(judge(&costs(&[("Storage", &[12.0], 1.0)]), &days()).is_empty(), "too small to matter");
        assert!(judge(&costs(&[("Storage", &[130.0], 100.0)]), &days()).is_empty(), "within the usual");
        let mut weekly = vec![100.0; 28];
        (0..28).step_by(7).for_each(|day| weekly[day] = 400.0);
        assert!(judge(&costs(&[("Batch", &weekly, 100.0)]), &days()).is_empty(), "every week");
        assert!(judge(&costs(&[("Storage", &[100.0; 28], 100.0)]), &days()).is_empty());
        // The new level is the usual one after a week.
        assert!(judge(&costs(&[("Storage", &[300.0; 9], 100.0)]), &days()).is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn a_growth_is_told_once_and_ends() {
        crate::test_database::with_test_database(|db| async move {
            let mut client = PgWireClient::connect(&db.cfg).await.expect("connection");
            let real_days = |newest: f64| {
                let mut costs = costs(&[("Virtual Machines", &[newest], 100.0)]);
                for (row, ago) in costs.services.iter_mut().zip(0..) {
                    row.day = utc_date_days_ago_iso(COMPLETE_AFTER_DAYS + ago)[..10].to_string();
                }
                costs
            };
            let alerts = "SELECT string_agg(value->>'vector' || '|' || COALESCE(value->>'state', 'open') || '|' || updated_at, ' ') \
                 FROM state_kv WHERE key LIKE 'runtime:operational-alert:%'";
            watch(&mut client, &real_days(400.0)).await.expect("judged");
            let told = db.scalar(alerts).await;
            assert!(told.contains("Daily cost rose from 100 USD to 400 USD|open"), "{told}");
            watch(&mut client, &real_days(400.0)).await.expect("judged");
            assert_eq!(db.scalar(alerts).await, told, "nothing new");
            watch(&mut client, &real_days(101.0)).await.expect("judged");
            assert!(!db.scalar(alerts).await.contains("|open|"));
        })
        .await;
    }
}
