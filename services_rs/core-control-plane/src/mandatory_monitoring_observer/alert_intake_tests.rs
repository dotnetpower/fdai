// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

use super::*;
use crate::mandatory_monitoring_observer::{MandatoryMonitoringObserverConfig, MandatoryMonitoringObserverState};
use fdai_adapter_kafka::KafkaFetchedRecord;
use std::collections::VecDeque;

fn state() -> MandatoryMonitoringObserverState {
    MandatoryMonitoringObserverState::new(MandatoryMonitoringObserverConfig {
        enabled: true,
        scheduler_enabled: false,
        fast_lane_interval_secs: 300,
        baseline_lane_interval_secs: 900,
        weekly_drift_interval_secs: 604_800,
        policy: Default::default(),
        policy_source: String::from("test"),
        policy_load_error: None,
        webhook_secret_token: None,
    })
}

#[derive(Default)]
struct Script {
    batches: VecDeque<Result<KafkaFetchBatch, String>>,
    requested: Vec<(i32, i64)>,
    earliest_calls: usize,
}

impl AlertSession for Script {
    async fn partitions(&mut self, _: &str) -> Result<Vec<i32>, String> {
        Ok(vec![0])
    }
    async fn earliest(&mut self, _: &str, _: i32) -> Result<i64, String> {
        self.earliest_calls += 1;
        Ok(5)
    }
    async fn fetch(&mut self, _: &str, partition: i32, offset: i64, _: i32) -> Result<KafkaFetchBatch, String> {
        self.requested.push((partition, offset));
        self.batches.pop_front().unwrap_or_else(|| {
            Ok(KafkaFetchBatch { high_watermark: offset, next_offset: offset, records: Vec::new() })
        })
    }
}

fn batch(from: i64, values: &[&[u8]]) -> Result<KafkaFetchBatch, String> {
    let records: Vec<_> = values
        .iter()
        .zip(from..)
        .map(|(v, offset)| KafkaFetchedRecord { offset, key: Vec::new(), value: v.to_vec() })
        .collect();
    let next = from + records.len() as i64;
    Ok(KafkaFetchBatch { high_watermark: next, next_offset: next, records })
}

fn alert(op: &str) -> Vec<u8> {
    json!({
        "schemaId": "azureMonitorCommonAlertSchema",
        "data": {
            "essentials": { "alertRule": "fdai-al-22", "monitoringService": "Activity Log - Administrative", "firedDateTime": "2026-06-01T00:00:00Z" },
            "alertContext": {
                "operationName": op, "status": "Succeeded", "caller": "user@example.invalid",
                "resourceId": "/subscriptions/00000000-0000-0000-0000-000000000001/resourceGroups/rg/providers/Microsoft.Compute/disks/d1"
            }
        }
    })
    .to_string()
    .into_bytes()
}

#[tokio::test]
async fn records_reach_the_webhook_dispatcher_and_bad_ones_do_not_block() -> Result<(), String> {
    let st = state();
    let good = alert("Microsoft.Compute/disks/beginGetAccess/action");
    let mut s = Script { batches: VecDeque::from([batch(5, &[b"\xff\xfe", b"[]", &good])]), ..Default::default() };
    let mut offsets = BTreeMap::new();
    st.poll_alert_partitions(&mut s, "t", &[0], &mut offsets).await?;
    st.poll_alert_partitions(&mut s, "t", &[0], &mut offsets).await?;

    assert_eq!(s.requested, vec![(0, 5), (0, 8)]);
    assert_eq!(s.earliest_calls, 1);
    let rt = st.alert_intake.read().await.clone();
    assert_eq!((rt.records_rejected, rt.alerts_received, rt.alerts_dispatched), (2, 1, 1));
    assert_eq!(rt.last_alert_rule.as_deref(), Some("fdai-al-22"));
    assert!(rt.connected_at(current_unix_ms()) && !rt.connected_at(current_unix_ms() + 121_000));
    Ok(())
}

#[tokio::test]
async fn a_failed_poll_keeps_the_offset_and_expired_offsets_restart_visibly() -> Result<(), String> {
    let st = state();
    let mut s = Script {
        batches: VecDeque::from([
            Err(String::from("kafka FetchResponse v4 partition error_code=16")),
            Err(String::from("kafka FetchResponse v4 partition error_code=1")),
        ]),
        ..Default::default()
    };
    let mut offsets = BTreeMap::from([(0, 3)]);
    assert!(st.poll_alert_partitions(&mut s, "t", &[0], &mut offsets).await.is_err());
    assert_eq!(offsets.get(&0), Some(&3));
    assert!(st.alert_intake.read().await.last_poll_ok_ms.is_none());

    st.poll_alert_partitions(&mut s, "t", &[0], &mut offsets).await?;
    assert_eq!(offsets.get(&0), Some(&5));
    assert!(st.alert_intake.read().await.last_error.as_deref().is_some_and(|e| e.contains("expired")));
    Ok(())
}

#[test]
fn only_event_hubs_endpoints_receive_the_token() -> Result<(), String> {
    let parse = |b: &str, t: Option<&str>| {
        AlertIntakeConfig::from_lookup(|k| match k {
            "FDAI_MANDATORY_ALERT_EVENTHUB_BOOTSTRAP" => Some(b.to_string()),
            _ => t.map(String::from),
        })
    };
    let ok = parse(" NS-1.servicebus.windows.net:9093 ", None)?.ok_or("configured")?;
    assert_eq!(ok.topic, DEFAULT_ALERT_TOPIC);
    assert_eq!(ok.token_scope(), "https://ns-1.servicebus.windows.net/.default");
    assert_eq!(parse("", None)?, None);
    for bad in [
        "ns.servicebus.windows.net", "ns.servicebus.windows.net:9092", ".servicebus.windows.net:9093",
        "evil.example.invalid:9093", "evil.example.invalid/.servicebus.windows.net:9093",
        "ns.servicebus.windows.net.example.invalid:9093", "a@b.servicebus.windows.net:9093",
    ] {
        assert!(parse(bad, None).is_err(), "{bad}");
    }
    assert!(parse("ns.servicebus.windows.net:9093", Some("a b")).is_err());
    Ok(())
}

#[test]
fn stored_offsets_ignore_garbage() {
    let blob = json!({ "next_offsets": { "0": 7, "x": 1, "1": -4, "2": "9" } });
    assert_eq!(decode_offsets(&blob), BTreeMap::from([(0, 7)]));
    assert!(decode_offsets(&json!([])).is_empty());
}

#[tokio::test]
async fn undecodable_batches_are_counted_not_silently_skipped() -> Result<(), String> {
    let st = state();
    let skipped = Ok(KafkaFetchBatch { high_watermark: 9, next_offset: 9, records: Vec::new() });
    let mut s = Script { batches: VecDeque::from([skipped]), ..Default::default() };
    let mut offsets = BTreeMap::from([(0, 5)]);
    st.poll_alert_partitions(&mut s, "t", &[0], &mut offsets).await?;
    let rt = st.alert_intake.read().await.clone();
    assert_eq!((rt.records_rejected, offsets[&0]), (4, 9));
    assert_eq!(rt.last_error.as_deref(), Some("records_could_not_be_decoded"));
    Ok(())
}
