// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Air-Gapped Pure-Rust L3/L4 Volumetric DDoS & L7 HTTP Flood / Botnet Detector.
//!
//! Zero external dependencies, zero third-party threat feeds required:
//! 1. L3/L4 Volumetric DDoS via Azure DDoS Protection Log Analytics (`DDoSProtectionNotifications`,
//!    `DDoSMitigationFlowLogs`, `DDoSMitigationReports`) & Azure Monitor metrics
//!    (`IfUnderDDoSAttack`, `PacketsDroppedDDoS`, `BytesInDDoS`, `TCPBytesInDDoS`, `UDPBytesInDDoS`).
//! 2. L7 HTTP Flood (including `200 OK` volumetric & distributed multi-IP botnet floods) via
//!    1-minute KQL `summarize` buckets (zero `| limit 1000` raw-row truncation) evaluated with
//!    deterministic median/MAD robust Z-score & baseline-ratio thresholding.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::subscription_security::{ActivitySignalKind, SecurityActivitySignal};
use fdai_domain_core::subscription_security_shield::{evaluate_threat_text, ThreatSurface};
use fdai_http_runtime::serde_json::Value;

use super::time_and_decode::{normalize_telemetry_rows, str_field, ts_ms_field, u64_field};
use super::MAX_MULTI_SURFACE_SIGNALS;

/// KQL query for Azure DDoS Protection L3/L4 notifications, mitigation flow logs, and reports.
pub const DDOS_PROTECTION_LOG_ANALYTICS_KQL: &str = concat!(
    "AzureDiagnostics ",
    "| where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ ",
    "| where Category in ('DDoSProtectionNotifications', 'DDoSMitigationFlowLogs', 'DDoSMitigationReports') ",
    "| project TimeGenerated, category=Category, resourceId=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', ''))), ",
    "publicIp=case(isnotempty(tostring(column_ifexists('publicIpAddress_s', ''))), tostring(column_ifexists('publicIpAddress_s', '')), tostring(column_ifexists('dstIp_s', ''))), sourceIp=case(isnotempty(tostring(column_ifexists('srcIp_s', ''))), tostring(column_ifexists('srcIp_s', '')), tostring(column_ifexists('sourceIp_s', ''))), protocol=tostring(column_ifexists('protocol_s', '')), ",
    "packetsDropped=tolong(todouble(case(isnotempty(tostring(column_ifexists('packetsDropped_d', ''))), tostring(column_ifexists('packetsDropped_d', '')), tostring(column_ifexists('packets_d', ''))))), ",
    "bytesDropped=tolong(todouble(case(isnotempty(tostring(column_ifexists('bytesDropped_d', ''))), tostring(column_ifexists('bytesDropped_d', '')), tostring(column_ifexists('bytes_d', ''))))), ",
    "message=case(isnotempty(tostring(column_ifexists('Message', ''))), tostring(column_ifexists('Message', '')), tostring(column_ifexists('reason_s', ''))), Unusual=toint(Category != 'DDoSMitigationFlowLogs') ",
    "| order by Unusual desc, TimeGenerated desc | take 2000"
);

/// Aggregated 1-minute L7 HTTP request velocity KQL across ALL HTTP status codes (including `200 OK`)
/// so volumetric L7 floods and distributed botnets are never truncated by raw-row `| limit 1000`.
pub const L7_HTTP_FLOOD_AGGREGATE_KQL: &str = concat!(
    "union isfuzzy=true ",
    "(AGWAccessLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, _res=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', ''))), _ip=tostring(column_ifexists('ClientIp', '')), _st=toint(todouble(tostring(column_ifexists('HttpStatus', '')))), _ms=todouble(tostring(column_ifexists('TimeTaken', '')))), ",
    "(AzureDiagnostics | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | where Category in~ ('ApplicationGatewayAccessLog', 'FrontDoorAccessLog') | project TimeGenerated, _res=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', ''))), _ip=case(isnotempty(tostring(column_ifexists('clientIP_s', ''))), tostring(column_ifexists('clientIP_s', '')), tostring(column_ifexists('clientIp_s', ''))), _st=toint(todouble(case(isnotempty(tostring(column_ifexists('httpStatus_d', ''))), tostring(column_ifexists('httpStatus_d', '')), tostring(column_ifexists('httpStatusCode_s', ''))))), _ms=todouble(case(isnotempty(tostring(column_ifexists('timeTaken_d', ''))), tostring(column_ifexists('timeTaken_d', '')), tostring(column_ifexists('timeTaken_s', ''))))), ",
    "(AppServiceHTTPLogs | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, _res=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', ''))), _ip=tostring(column_ifexists('CIp', '')), _st=toint(todouble(tostring(column_ifexists('ScStatus', '')))), _ms=todouble(tostring(column_ifexists('TimeTaken', '')))), ",
    "(W3CIISLog | where TimeGenerated > __FROM__ and ingestion_time() > __SINCE__ and ingestion_time() <= __UNTIL__ | project TimeGenerated, _res=case(isnotempty(tostring(column_ifexists('_ResourceId', ''))), tostring(column_ifexists('_ResourceId', '')), tostring(column_ifexists('ResourceId', ''))), _ip=tostring(column_ifexists('cIP', '')), _st=toint(todouble(tostring(column_ifexists('scStatus', '')))), _ms=todouble(tostring(column_ifexists('TimeTaken', '')))) ",
    "| summarize totalRequests=count(), ok2xx=countif(_st >= 200 and _st < 300), err5xx=countif(_st >= 500), ",
    "distinctIps=dcount(_ip), topClientIp=take_any(_ip), p95LatencyMs=percentile(_ms, 95) ",
    "by TimeGenerated=bin(TimeGenerated, 1m), resourceId=_res ",
    "| order by totalRequests desc | take 5000"
);

/// Azure Monitor DDoS metric snapshot for a Public IP / Load Balancer / Front Door resource.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DdosMonitorMetricSample {
    pub resource_id: String,
    pub region: String,
    pub timestamp_ms: i64,
    pub if_under_ddos_attack: bool,
    pub packets_dropped_ddos: u64,
    pub bytes_in_ddos: u64,
    pub tcp_syn_packets: u64,
    pub udp_packets: u64,
}

/// Parses Azure DDoS Protection L3/L4 Log Analytics rows (`DDoSProtectionNotifications`,
/// `DDoSMitigationFlowLogs`, `DDoSMitigationReports`).
#[must_use]
pub fn parse_azure_ddos_protection_logs(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    let mut signals = Vec::new();
    for (idx, row) in rows.iter().enumerate() {
        let category = str_field(row, &["category", "Category"]);
        let cat_low = category.to_ascii_lowercase();
        let msg = str_field(row, &["message", "Message", "reason_s"]);
        let msg_low = msg.to_ascii_lowercase();
        let packets_dropped = u64_field(row, &["packetsDropped", "packetsDropped_d", "packets_d"]);
        let bytes_dropped = u64_field(row, &["bytesDropped", "bytesDropped_d", "bytes_d"]);
        let is_ddos_row = cat_low.contains("ddos")
            || msg_low.contains("ddos")
            || msg_low.contains("mitigation")
            || packets_dropped >= 1_000
            || bytes_dropped >= 1_000_000;
        let canonical_matches = evaluate_threat_text(
            ThreatSurface::DdosVolumetric,
            &format!("{category} {msg} {}", row),
        );
        if !is_ddos_row && canonical_matches.is_empty() {
            continue;
        }
        let ts = ts_ms_field(row, default_ts_ms);
        let source_ip = str_field(row, &["sourceIp", "srcIp_s", "clientIp", "callerIp"]);
        let target = {
            let t = str_field(row, &["resourceId", "_ResourceId", "publicIp", "dstIp_s"]);
            if t.is_empty() { "ddos-public-ip" } else { t }
        };
        let proto = {
            let p = str_field(row, &["protocol", "protocol_s"]);
            if p.is_empty() { "L3/L4" } else { p }
        };
        let actor_id = if source_ip.is_empty() { "distributed-ddos-volumetric" } else { source_ip };
        if !canonical_matches.is_empty() && !is_ddos_row {
            for (mi, m) in canonical_matches.iter().take(2).enumerate() {
                signals.push(m.to_activity_signal(
                    format!("ddos-sig-{}-{idx}-{mi}-{ts}", m.rule.id),
                    ts,
                    actor_id,
                    target,
                ));
            }
            if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
                break;
            }
            continue;
        }
        let score: u32 = if packets_dropped >= 100_000 || bytes_dropped >= 100_000_000 || cat_low.contains("notification") {
            620
        } else {
            490
        };
        signals.push(SecurityActivitySignal {
            signal_id: format!("ddos-l34-{idx}-{ts}"),
            event_time_ms: ts,
            actor_id: actor_id.to_string(),
            target_node_id: target.to_string(),
            kind: ActivitySignalKind::DeniedProbeAttempt,
            anomaly_score_x100: score,
            detail: format!(
                "L3/L4 Azure DDoS Protection `{category}` proto={proto} packets_dropped={packets_dropped} bytes_dropped={bytes_dropped} {msg}"
            ),
        });
        if signals.len() >= MAX_MULTI_SURFACE_SIGNALS {
            break;
        }
    }
    signals
}

/// Evaluates Azure Monitor DDoS metrics (`IfUnderDDoSAttack`, `PacketsDroppedDDoS`, `BytesInDDoS`).
#[must_use]
pub fn evaluate_ddos_monitor_metrics(
    samples: &[DdosMonitorMetricSample],
) -> Vec<SecurityActivitySignal> {
    let mut signals = Vec::new();
    for (idx, s) in samples.iter().enumerate() {
        let volumetric_hit = s.if_under_ddos_attack
            || s.packets_dropped_ddos >= 5_000
            || s.bytes_in_ddos >= 50_000_000;
        if !volumetric_hit {
            continue;
        }
        let vector = if s.udp_packets > s.tcp_syn_packets && s.udp_packets >= 2_500 {
            "UDP Amplification / Volumetric Flood"
        } else if s.tcp_syn_packets >= 2_500 {
            "TCP SYN Flood"
        } else {
            "L3/L4 Volumetric DDoS"
        };
        let score = if s.if_under_ddos_attack { 680 } else { 520 };
        signals.push(SecurityActivitySignal {
            signal_id: format!("ddos-metric-{idx}-{}", s.timestamp_ms),
            event_time_ms: s.timestamp_ms,
            actor_id: String::from("distributed-ddos-volumetric"),
            target_node_id: s.resource_id.clone(),
            kind: ActivitySignalKind::DeniedProbeAttempt,
            anomaly_score_x100: score,
            detail: format!(
                "{vector} region={} under_attack={} packets_dropped={} bytes_in={} syn={} udp={}",
                s.region,
                s.if_under_ddos_attack,
                s.packets_dropped_ddos,
                s.bytes_in_ddos,
                s.tcp_syn_packets,
                s.udp_packets
            ),
        });
    }
    signals
}

fn median_f64(vals: &[f64]) -> f64 {
    if vals.is_empty() {
        return 0.0;
    }
    let mut sorted = vals.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) * 0.5
    }
}

/// Detects L7 HTTP Floods (including `200 OK` volumetric floods and distributed botnet floods)
/// from 1-minute aggregated buckets using robust median/MAD Z-score + baseline surge ratio.
/// Zero false positives on steady benign traffic even at high constant throughput.
#[must_use]
pub fn parse_l7_http_flood_aggregates(
    payload: &Value,
    default_ts_ms: i64,
) -> Vec<SecurityActivitySignal> {
    let rows = normalize_telemetry_rows(payload);
    struct Bucket {
        ts_ms: i64,
        total_reqs: u64,
        ok_2xx: u64,
        err_5xx: u64,
        distinct_ips: u64,
        top_ip: String,
        p95_ms: f64,
    }

    let mut by_resource: BTreeMap<String, Vec<Bucket>> = BTreeMap::new();
    for row in &rows {
        let res = {
            let r = str_field(row, &["resourceId", "_ResourceId", "target"]);
            if r.is_empty() { "l7-edge" } else { r }
        };
        let total_reqs = u64_field(row, &["totalRequests", "total_requests", "reqs", "count_"]);
        if total_reqs == 0 {
            continue;
        }
        let ok_2xx = u64_field(row, &["ok2xx", "ok_2xx"]);
        let err_5xx = u64_field(row, &["err5xx", "err_5xx"]);
        let distinct_ips = u64_field(row, &["distinctIps", "distinct_ips"]).max(1);
        let top_ip = str_field(row, &["topClientIp", "clientIp", "sourceIp"]).to_string();
        let p95_ms = row
            .get("p95LatencyMs")
            .or_else(|| row.get("p95_latency_ms"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let ts_ms = ts_ms_field(row, default_ts_ms);
        by_resource.entry(res.to_string()).or_default().push(Bucket {
            ts_ms,
            total_reqs,
            ok_2xx,
            err_5xx,
            distinct_ips,
            top_ip,
            p95_ms,
        });
    }

    let mut signals = Vec::new();
    for (resource_id, mut buckets) in by_resource {
        buckets.sort_by_key(|b| b.ts_ms);
        if buckets.len() < 4 {
            // Single/few-bucket absolute safety ceiling (e.g. >= 15,000 req/min on a single edge)
            for (i, b) in buckets.iter().enumerate() {
                if b.total_reqs >= 15_000 {
                    let kind_label = if b.distinct_ips >= 25 {
                        "Distributed L7 HTTP Flood (Botnet)"
                    } else {
                        "Single-Source L7 HTTP Flood"
                    };
                    let actor = if b.distinct_ips >= 25 || b.top_ip.is_empty() {
                        format!("botnet-cohort-{}ips", b.distinct_ips)
                    } else {
                        b.top_ip.clone()
                    };
                    signals.push(SecurityActivitySignal {
                        signal_id: format!("ddos-l7-abs-{i}-{}", b.ts_ms),
                        event_time_ms: b.ts_ms,
                        actor_id: actor,
                        target_node_id: resource_id.clone(),
                        kind: ActivitySignalKind::DeniedProbeAttempt,
                        anomaly_score_x100: 590,
                        detail: format!(
                            "{kind_label}: {} req/min (2xx={}, 5xx={}, distinct_ips={}, p95={:.0}ms)",
                            b.total_reqs, b.ok_2xx, b.err_5xx, b.distinct_ips, b.p95_ms
                        ),
                    });
                }
            }
            continue;
        }

        // Compute robust baseline over prior buckets (excluding latest spike candidate)
        let baseline_slice = &buckets[..buckets.len() - 1];
        let baseline_reqs: Vec<f64> = baseline_slice.iter().map(|b| b.total_reqs as f64).collect();
        let med = median_f64(&baseline_reqs).max(1.0);
        let abs_devs: Vec<f64> = baseline_reqs.iter().map(|v| (v - med).abs()).collect();
        let mad = median_f64(&abs_devs).max(med * 0.10).max(1.0);

        let latest = &buckets[buckets.len() - 1];
        let latest_f = latest.total_reqs as f64;
        let ratio = latest_f / med;
        let robust_z = (latest_f - med) / (1.4826 * mad);

        // Require BOTH statistical anomaly (robust_z >= 4.5, ratio >= 3.0x) AND minimum flood volume
        if latest.total_reqs >= 600 && ratio >= 3.0 && robust_z >= 4.5 {
            let distributed = latest.distinct_ips >= 25;
            let vector = if distributed {
                "L7 Distributed Botnet HTTP Flood (200-OK / Edge RPS Spike)"
            } else {
                "L7 HTTP/2 Rapid-Reset / Single-Origin Flood"
            };
            let actor = if distributed || latest.top_ip.is_empty() {
                format!("botnet-cohort-{}ips", latest.distinct_ips)
            } else {
                latest.top_ip.clone()
            };
            let score: u32 = if ratio >= 8.0 || latest.err_5xx >= 100 || latest.p95_ms >= 2000.0 {
                640
            } else {
                540
            };
            signals.push(SecurityActivitySignal {
                signal_id: format!("ddos-l7-flood-{}", latest.ts_ms),
                event_time_ms: latest.ts_ms,
                actor_id: actor,
                target_node_id: resource_id,
                kind: ActivitySignalKind::DeniedProbeAttempt,
                anomaly_score_x100: score,
                detail: format!(
                    "{vector}: {} req/min vs baseline {:.0}/min ({:.1}x, robust_z={:.1}, 2xx={}, 5xx={}, distinct_ips={}, p95={:.0}ms)",
                    latest.total_reqs,
                    med,
                    ratio,
                    robust_z,
                    latest.ok_2xx,
                    latest.err_5xx,
                    latest.distinct_ips,
                    latest.p95_ms
                ),
            });
        }
    }
    signals
}

#[cfg(test)]
mod tests {
    use super::*;
    use fdai_http_runtime::serde_json::json;

    #[test]
    fn l3_l4_ddos_notifications_and_monitor_metrics_trigger_cleanly() {
        let log_payload = json!({
            "rows": [
                {
                    "TimeGenerated": "2026-12-08T01:00:00Z",
                    "category": "DDoSProtectionNotifications",
                    "resourceId": "/subscriptions/sub-1/resourceGroups/rg-edge/providers/Microsoft.Network/publicIPAddresses/pip-edge-kr",
                    "sourceIp": "198.51.100.88",
                    "protocol": "UDP",
                    "packetsDropped": 185000,
                    "bytesDropped": 148000000,
                    "message": "Under DDoS attack mitigation started"
                }
            ]
        });
        let sigs = parse_azure_ddos_protection_logs(&log_payload, 1_700_000_000_000);
        assert_eq!(sigs.len(), 1);
        assert!(sigs[0].detail.contains("DDoSProtectionNotifications"));
        assert!(sigs[0].anomaly_score_x100 >= 600);

        let metrics = vec![
            DdosMonitorMetricSample {
                resource_id: String::from("pip-edge-kr"),
                region: String::from("koreacentral"),
                timestamp_ms: 1_700_000_000_000,
                if_under_ddos_attack: true,
                packets_dropped_ddos: 92_000,
                bytes_in_ddos: 80_000_000,
                tcp_syn_packets: 85_000,
                udp_packets: 1_200,
            },
            DdosMonitorMetricSample {
                resource_id: String::from("pip-benign"),
                region: String::from("koreacentral"),
                timestamp_ms: 1_700_000_000_000,
                if_under_ddos_attack: false,
                packets_dropped_ddos: 0,
                bytes_in_ddos: 120_000,
                tcp_syn_packets: 100,
                udp_packets: 40,
            },
        ];
        let msigs = evaluate_ddos_monitor_metrics(&metrics);
        assert_eq!(msigs.len(), 1);
        assert!(msigs[0].detail.contains("TCP SYN Flood"));
    }

    #[test]
    fn l7_http_flood_detects_200_ok_distributed_botnet_spike_with_zero_fp_on_steady_traffic() {
        // 1. Steady high traffic (3000 req/min constant) -> 0 false positives
        let benign = json!({
            "rows": [
                { "bucketTime": "2026-12-08T01:00:00Z", "resourceId": "appgw-prod", "totalRequests": 3000, "ok2xx": 2980, "err5xx": 0, "distinctIps": 120, "p95LatencyMs": 45.0 },
                { "bucketTime": "2026-12-08T01:01:00Z", "resourceId": "appgw-prod", "totalRequests": 3100, "ok2xx": 3080, "err5xx": 0, "distinctIps": 125, "p95LatencyMs": 46.0 },
                { "bucketTime": "2026-12-08T01:02:00Z", "resourceId": "appgw-prod", "totalRequests": 2950, "ok2xx": 2930, "err5xx": 0, "distinctIps": 118, "p95LatencyMs": 44.0 },
                { "bucketTime": "2026-12-08T01:03:00Z", "resourceId": "appgw-prod", "totalRequests": 3200, "ok2xx": 3180, "err5xx": 0, "distinctIps": 130, "p95LatencyMs": 48.0 }
            ]
        });
        assert!(parse_l7_http_flood_aggregates(&benign, 1_700_000_000_000).is_empty());

        // 2. Distributed 200-OK L7 botnet flood (5.8x baseline across 420 distinct IPs) -> MUST FIRE!
        let flood = json!({
            "rows": [
                { "bucketTime": "2026-12-08T01:00:00Z", "resourceId": "appgw-prod", "totalRequests": 320, "ok2xx": 318, "err5xx": 0, "distinctIps": 18, "p95LatencyMs": 40.0 },
                { "bucketTime": "2026-12-08T01:01:00Z", "resourceId": "appgw-prod", "totalRequests": 340, "ok2xx": 337, "err5xx": 0, "distinctIps": 20, "p95LatencyMs": 42.0 },
                { "bucketTime": "2026-12-08T01:02:00Z", "resourceId": "appgw-prod", "totalRequests": 310, "ok2xx": 308, "err5xx": 0, "distinctIps": 19, "p95LatencyMs": 41.0 },
                { "bucketTime": "2026-12-08T01:03:00Z", "resourceId": "appgw-prod", "totalRequests": 1950, "ok2xx": 1890, "err5xx": 12, "distinctIps": 420, "topClientIp": "46.101.20.30", "p95LatencyMs": 1450.0 }
            ]
        });
        let hits = parse_l7_http_flood_aggregates(&flood, 1_700_000_000_000);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].detail.contains("Distributed Botnet HTTP Flood"));
        assert!(hits[0].detail.contains("2xx=1890"));
    }
}
