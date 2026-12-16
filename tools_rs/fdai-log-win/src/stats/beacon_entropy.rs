//! Shannon entropy, DNS tunneling / DGA detection, and low-jitter C2 beaconing tracker (`GAP-096`, `GAP-118`).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use crate::detectors::active_directory::make_finding;
use crate::model::{
    is_private_or_loopback_ip, BehavioralAnomalyRow, ForensicFinding, LogDomain, OnPremEvent,
    Severity,
};

const MAX_BEACON_KEYS: usize = 4_096;
const MAX_TIMESTAMPS_PER_KEY: usize = 64;

/// Compute Shannon entropy (bits per byte) of an ASCII/UTF-8 string.
#[must_use]
pub fn shannon_entropy(input: &str) -> f64 {
    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return 0.0;
    }
    let mut freq = [0u32; 256];
    for &b in bytes {
        freq[b as usize] += 1;
    }
    let len = bytes.len() as f64;
    let mut ent = 0.0;
    for &c in &freq {
        if c > 0 {
            let p = (c as f64) / len;
            ent -= p * p.log2();
        }
    }
    ent
}

/// Streaming tracker for DNS tunneling (high-entropy subdomains / TXT bursts) and
/// periodic C2 beaconing (low coefficient-of-variation interval series).
#[derive(Default)]
pub struct BeaconAndEntropyTracker {
    /// `(host_or_actor, external_target)` -> sorted sample timestamps (ms)
    contact_times: BTreeMap<(String, String), Vec<i64>>,
    /// `(source_ip, root_domain)` -> high-entropy DNS query count
    dns_tunnel_counts: BTreeMap<(String, String), u32>,
    dns_tunnel_alerted: std::collections::BTreeSet<(String, String)>,
}

impl BeaconAndEntropyTracker {
    pub fn ingest(&mut self, ev: &OnPremEvent, out: &mut Vec<ForensicFinding>) {
        // 1) DNS Tunneling / DGA high-entropy subdomain detection
        let ch_low = ev.channel.to_ascii_lowercase();
        let dns_query = ev
            .field_ci("dns_query")
            .or_else(|| ev.field_ci("QueryName"))
            .unwrap_or_else(|| {
                if ev.channel == "DNS-Debug"
                    || (ev.event_id == Some(22) && ch_low.contains("sysmon"))
                {
                    ev.target_object.as_str()
                } else {
                    ""
                }
            });
        if !dns_query.is_empty() && dns_query.contains('.') {
            let clean = dns_query.trim().trim_end_matches('.');
            let labels: Vec<&str> = clean.split('.').collect();
            if labels.len() >= 3 {
                let first_label = labels[0];
                let root = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1])
                    .to_ascii_lowercase();
                let is_benign_cdn_or_os_root = matches!(
                    root.as_str(),
                    "in-addr.arpa"
                        | "ip6.arpa"
                        | "microsoft.com"
                        | "windowsupdate.com"
                        | "msedge.net"
                        | "akamaiedge.net"
                        | "akadns.net"
                        | "cloudfront.net"
                        | "amazonaws.com"
                        | "azureedge.net"
                        | "trafficmanager.net"
                        | "googleapis.com"
                        | "digicert.com"
                        | "verisign.com"
                );
                if !is_benign_cdn_or_os_root {
                    let ent = shannon_entropy(first_label);
                    let qtype = ev.field_ci("dns_qtype").unwrap_or("");
                    let suspicious_label =
                        (first_label.len() >= 28 && ent >= 3.85) || first_label.len() >= 52;
                    let suspicious_txt =
                        matches!(qtype, "TXT" | "NULL") && first_label.len() >= 18 && ent >= 3.5;

                    if suspicious_label || suspicious_txt {
                        let key = (
                            if ev.source_ip.is_empty() {
                                ev.computer.clone()
                            } else {
                                ev.source_ip.clone()
                            },
                            root.clone(),
                        );
                        if self.dns_tunnel_counts.len() < MAX_BEACON_KEYS {
                            let cnt = self.dns_tunnel_counts.entry(key.clone()).or_insert(0);
                            *cnt = cnt.saturating_add(1);
                            if *cnt >= 3 && self.dns_tunnel_alerted.insert(key) {
                                out.push(make_finding(
                                    ev,
                                    "NET-DNS-TUNNEL-001",
                                    LogDomain::EdgeNetworkVpn,
                                    Severity::High,
                                    format!("DNS Tunneling/DGA (entropy={ent:.2}, len={})", first_label.len()),
                                    clean.to_string(),
                                    format!(
                                        "High-entropy DNS subdomain queries ({cnt}+) to `{root}` (label len={}, Shannon entropy={ent:.2}, qtype={qtype}) indicate DNS tunneling or DGA C2.",
                                        first_label.len()
                                    ),
                                    format!(
                                        "`{root}` 도메인으로 고엔트로피 서브도메인 DNS 질의가 {cnt}회 이상 반복되었습니다 (라벨 길이={}, 엔트로피={ent:.2}). DNS 터널링 또는 DGA C2 통신 가능성이 높습니다.",
                                        first_label.len()
                                    ),
                                ));
                            }
                        }
                    }
                }
            }
        }

        // 2) Record periodic outbound/external contact timestamps for C2 beaconing detection.
        // Skip benign inbound public web GET/HEAD healthchecks on IIS/HTTPERR so uptime probes
        // and load-balancer checks do not false-positive as outbound C2 beaconing.
        let is_benign_inbound_web = matches!(ev.domain, Some(LogDomain::IisW3c | LogDomain::HttpErr))
            && (ev.http_method.eq_ignore_ascii_case("GET")
                || ev.http_method.eq_ignore_ascii_case("HEAD"))
            && matches!(ev.http_status, Some(200 | 301 | 302 | 304));
        if !is_benign_inbound_web
            && ev.timestamp_ms > 0
            && !ev.source_ip.is_empty()
            && !is_private_or_loopback_ip(&ev.source_ip)
        {
            let host_key = if !ev.computer.is_empty() {
                ev.computer.to_ascii_lowercase()
            } else if !ev.actor.is_empty() {
                ev.actor.to_ascii_lowercase()
            } else {
                String::from("server")
            };
            let target_key = ev.source_ip.clone();
            let key = (host_key, target_key);
            if self.contact_times.contains_key(&key) || self.contact_times.len() < MAX_BEACON_KEYS {
                let list = self.contact_times.entry(key).or_default();
                if list.len() < MAX_TIMESTAMPS_PER_KEY {
                    list.push(ev.timestamp_ms);
                }
            }
        }
    }

    /// Analyze collected contact timestamp series for low-jitter periodic C2 beaconing.
    #[must_use]
    pub fn finalize_beacons(&self) -> Vec<BehavioralAnomalyRow> {
        let mut anomalies = Vec::new();
        for ((host, ext_ip), times) in &self.contact_times {
            if times.len() < 8 {
                continue;
            }
            let mut sorted = times.clone();
            sorted.sort_unstable();
            let mut deltas: Vec<f64> = Vec::with_capacity(sorted.len() - 1);
            for w in sorted.windows(2) {
                let d_sec = (w[1] - w[0]) as f64 / 1000.0;
                // Focus on classic C2 sleep intervals: 5 seconds to 1 hour
                if (5.0..=3600.0).contains(&d_sec) {
                    deltas.push(d_sec);
                }
            }
            if deltas.len() < 7 {
                continue;
            }
            let mean = deltas.iter().sum::<f64>() / deltas.len() as f64;
            if mean < 5.0 {
                continue;
            }
            let var = deltas
                .iter()
                .map(|d| {
                    let diff = d - mean;
                    diff * diff
                })
                .sum::<f64>()
                / deltas.len() as f64;
            let stddev = var.sqrt();
            let cv = stddev / mean; // coefficient of variation (jitter ratio)

            // Very regular interval (CV <= 0.15 => <= 15% jitter) strongly suggests automated C2 beacon
            if cv <= 0.15 {
                let risk = if cv <= 0.05 { 88 } else { 72 };
                anomalies.push(BehavioralAnomalyRow {
                    kind: String::from("c2_beaconing"),
                    engine_source: String::from("BeaconEntropyEngine"),
                    actor_or_host: host.clone(),
                    target: ext_ip.clone(),
                    risk_score: risk,
                    severity: Some(if cv <= 0.05 {
                        Severity::High
                    } else {
                        Severity::Medium
                    }),
                    detail_en: format!(
                        "Periodic low-jitter communication ({} intervals, mean={mean:.1}s, stddev={stddev:.1}s, jitter CV={:.1}%) between `{host}` and external IP `{ext_ip}`.",
                        deltas.len(),
                        cv * 100.0
                    ),
                    detail_ko: format!(
                        "`{host}` ↔ 외부 IP `{ext_ip}` 간 일정 주기 저지터 통신이 관측되었습니다 ({}회 간격, 평균 {mean:.1}초, 표준편차 {stddev:.1}초, 지터 {:.1}%). C2 비커닝(Cobalt Strike/Sliver 등) 또는 비인가 에이전트 여부를 점검하세요.",
                        deltas.len(),
                        cv * 100.0
                    ),
                });
            }
        }
        anomalies.sort_by_key(|a| std::cmp::Reverse(a.risk_score));
        anomalies.truncate(64);
        anomalies
    }
}
