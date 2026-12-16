//! Single-pass streaming IIS / Web / Exchange HTTP operational, latency, error, exfiltration,
//! and HTTP.sys (`HTTPERR`) kernel-error analytics engine.
//!
//! Incorporates all classic IIS Health Check (IISHC) metrics (Top URLs, dynamic ASP/ASPX/ASHX URLs,
//! hourly hits & unique IPs, bytes & processing time per extension, status code & `sc-win32-status`
//! breakdowns, `401/403` authentication failures, Top 20 avg slowest URLs, Top 50 single longest
//! requests) alongside DFIR signals (large uploads/downloads, HTTPERR malformed/Slowloris/AppPool
//! crash detection).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::{BTreeMap, BTreeSet};

use crate::detectors::active_directory::make_finding;
use crate::model::{
    is_private_or_loopback_ip, ForensicFinding, HttpErrHourlyBucket, HttpErrReasonStat,
    HttpErrSampleEvent, HttpErrStats, LogDomain, OnPremEvent, Severity, WebClientIpStat,
    WebErrorGroupStat, WebExtensionStat, WebHourlyBucket, WebOperationalStats,
    WebSlowOrLargeRequest, WebStatusCodeStat, WebUrlHitStat,
};
use crate::time_util::{unix_ms_to_offset_hour_key, unix_ms_to_offset_iso};

const MAX_URLS_TRACKED: usize = 20_000;
const MAX_IPS_TRACKED: usize = 20_000;
const MAX_ERROR_GROUPS: usize = 10_000;
const MAX_UNIQUE_IPS_PER_BUCKET: usize = 4_096;
const MAX_HTTPERR_SAMPLES: usize = 200;

#[derive(Default)]
struct UrlAgg {
    hits: u64,
    error_hits: u64,
    unique_ips: BTreeSet<String>,
    total_sc_bytes: u64,
    total_cs_bytes: u64,
    total_time_ms: u64,
    time_samples: u64,
    min_time_ms: u64,
    max_time_ms: u64,
}

#[derive(Default)]
struct HourAgg {
    total_requests: u64,
    unique_ips: BTreeSet<String>,
    err_4xx: u64,
    err_5xx: u64,
    time_all_sum: u64,
    time_all_n: u64,
    time_ok_sum: u64,
    time_ok_n: u64,
    time_err_sum: u64,
    time_err_n: u64,
    total_sc_bytes: u64,
    total_cs_bytes: u64,
}

#[derive(Default)]
struct ExtAgg {
    hits: u64,
    total_sc_bytes: u64,
    total_cs_bytes: u64,
    total_time_ms: u64,
}

#[derive(Default)]
struct IpAgg {
    hits: u64,
    unique_uris: BTreeSet<String>,
    err_4xx: u64,
    err_5xx: u64,
    auth_401_403: u64,
    total_sc_bytes: u64,
    total_cs_bytes: u64,
    sample_ua: String,
}

#[derive(Default)]
struct ErrGroupAgg {
    count: u64,
    unique_ips: BTreeSet<String>,
}

/// Streaming accumulator for IIS W3C and Exchange HTTP logs.
pub struct WebStatsAccumulator {
    tz_offset_min: i32,
    top_n: usize,
    total_requests: u64,
    unique_ips: BTreeSet<String>,
    total_sc_bytes: u64,
    total_cs_bytes: u64,
    total_4xx: u64,
    total_5xx: u64,
    total_auth_failures: u64,
    time_sum_ms: u64,
    time_count: u64,
    max_time_ms: u64,
    urls: BTreeMap<String, UrlAgg>,
    hourly: BTreeMap<String, HourAgg>,
    extensions: BTreeMap<String, ExtAgg>,
    client_ips: BTreeMap<String, IpAgg>,
    user_agents: BTreeMap<String, u64>,
    status_counts: BTreeMap<u16, u64>,
    error_groups: BTreeMap<(String, u16, Option<u16>, Option<u32>), ErrGroupAgg>,
    slow_requests: Vec<WebSlowOrLargeRequest>,
    large_downloads: Vec<WebSlowOrLargeRequest>,
    large_uploads: Vec<WebSlowOrLargeRequest>,
}

impl WebStatsAccumulator {
    #[must_use]
    pub fn new(tz_offset_min: i32, top_n: usize) -> Self {
        Self {
            tz_offset_min,
            top_n: top_n.clamp(5, 100),
            total_requests: 0,
            unique_ips: BTreeSet::new(),
            total_sc_bytes: 0,
            total_cs_bytes: 0,
            total_4xx: 0,
            total_5xx: 0,
            total_auth_failures: 0,
            time_sum_ms: 0,
            time_count: 0,
            max_time_ms: 0,
            urls: BTreeMap::new(),
            hourly: BTreeMap::new(),
            extensions: BTreeMap::new(),
            client_ips: BTreeMap::new(),
            user_agents: BTreeMap::new(),
            status_counts: BTreeMap::new(),
            error_groups: BTreeMap::new(),
            slow_requests: Vec::new(),
            large_downloads: Vec::new(),
            large_uploads: Vec::new(),
        }
    }

    pub fn ingest(&mut self, ev: &OnPremEvent) {
        let domain = ev.domain.unwrap_or(LogDomain::GenericOnPrem);
        if !matches!(domain, LogDomain::IisW3c | LogDomain::ExchangeServer) {
            return;
        }
        if ev.http_uri.is_empty() && ev.http_status.is_none() && ev.http_method.is_empty() {
            return;
        }

        self.total_requests = self.total_requests.saturating_add(1);
        let ip = ev.source_ip.trim();
        if !ip.is_empty() && self.unique_ips.len() < 100_000 {
            self.unique_ips.insert(ip.to_string());
        }

        let sc = ev.sc_bytes.unwrap_or(0);
        let cs = ev.cs_bytes.unwrap_or(0);
        let tt = ev.time_taken_ms;
        self.total_sc_bytes = self.total_sc_bytes.saturating_add(sc);
        self.total_cs_bytes = self.total_cs_bytes.saturating_add(cs);

        let status = ev.http_status.unwrap_or(0);
        if status > 0 {
            *self.status_counts.entry(status).or_insert(0) += 1;
        }
        let is_4xx = (400..500).contains(&status);
        let is_5xx = status >= 500;
        let is_err = status >= 400;
        if is_4xx {
            self.total_4xx = self.total_4xx.saturating_add(1);
        }
        if is_5xx {
            self.total_5xx = self.total_5xx.saturating_add(1);
        }
        if matches!(status, 401 | 403) {
            self.total_auth_failures = self.total_auth_failures.saturating_add(1);
        }

        if let Some(ms) = tt {
            self.time_sum_ms = self.time_sum_ms.saturating_add(ms);
            self.time_count = self.time_count.saturating_add(1);
            if ms > self.max_time_ms {
                self.max_time_ms = ms;
            }
        }

        let uri_key = if ev.http_uri.is_empty() {
            String::from("/")
        } else {
            ev.http_uri.to_ascii_lowercase()
        };

        // 1. Per-URL aggregation
        if self.urls.contains_key(&uri_key) || self.urls.len() < MAX_URLS_TRACKED {
            let agg = self.urls.entry(uri_key.clone()).or_default();
            agg.hits = agg.hits.saturating_add(1);
            if is_err {
                agg.error_hits = agg.error_hits.saturating_add(1);
            }
            if !ip.is_empty() && agg.unique_ips.len() < MAX_UNIQUE_IPS_PER_BUCKET {
                agg.unique_ips.insert(ip.to_string());
            }
            agg.total_sc_bytes = agg.total_sc_bytes.saturating_add(sc);
            agg.total_cs_bytes = agg.total_cs_bytes.saturating_add(cs);
            if let Some(ms) = tt {
                if agg.time_samples == 0 || ms < agg.min_time_ms {
                    agg.min_time_ms = ms;
                }
                if ms > agg.max_time_ms {
                    agg.max_time_ms = ms;
                }
                agg.total_time_ms = agg.total_time_ms.saturating_add(ms);
                agg.time_samples = agg.time_samples.saturating_add(1);
            }
        }

        // 2. Per-hour aggregation (in configured display timezone)
        if ev.timestamp_ms > 0 {
            let hour_key = unix_ms_to_offset_hour_key(ev.timestamp_ms, self.tz_offset_min);
            let h = self.hourly.entry(hour_key).or_default();
            h.total_requests = h.total_requests.saturating_add(1);
            if !ip.is_empty() && h.unique_ips.len() < MAX_UNIQUE_IPS_PER_BUCKET {
                h.unique_ips.insert(ip.to_string());
            }
            if is_4xx {
                h.err_4xx = h.err_4xx.saturating_add(1);
            }
            if is_5xx {
                h.err_5xx = h.err_5xx.saturating_add(1);
            }
            h.total_sc_bytes = h.total_sc_bytes.saturating_add(sc);
            h.total_cs_bytes = h.total_cs_bytes.saturating_add(cs);
            if let Some(ms) = tt {
                h.time_all_sum = h.time_all_sum.saturating_add(ms);
                h.time_all_n = h.time_all_n.saturating_add(1);
                if (200..300).contains(&status) {
                    h.time_ok_sum = h.time_ok_sum.saturating_add(ms);
                    h.time_ok_n = h.time_ok_n.saturating_add(1);
                } else if is_err {
                    h.time_err_sum = h.time_err_sum.saturating_add(ms);
                    h.time_err_n = h.time_err_n.saturating_add(1);
                }
            }
        }

        // 3. Per-extension aggregation
        let ext = extract_url_extension(&uri_key);
        let e_agg = self.extensions.entry(ext).or_default();
        e_agg.hits = e_agg.hits.saturating_add(1);
        e_agg.total_sc_bytes = e_agg.total_sc_bytes.saturating_add(sc);
        e_agg.total_cs_bytes = e_agg.total_cs_bytes.saturating_add(cs);
        if let Some(ms) = tt {
            e_agg.total_time_ms = e_agg.total_time_ms.saturating_add(ms);
        }

        // 4. Per-client-IP aggregation
        if !ip.is_empty() && (self.client_ips.contains_key(ip) || self.client_ips.len() < MAX_IPS_TRACKED) {
            let ip_agg = self.client_ips.entry(ip.to_string()).or_default();
            ip_agg.hits = ip_agg.hits.saturating_add(1);
            if ip_agg.unique_uris.len() < 1024 {
                ip_agg.unique_uris.insert(uri_key.clone());
            }
            if is_4xx {
                ip_agg.err_4xx = ip_agg.err_4xx.saturating_add(1);
            }
            if is_5xx {
                ip_agg.err_5xx = ip_agg.err_5xx.saturating_add(1);
            }
            if matches!(status, 401 | 403) {
                ip_agg.auth_401_403 = ip_agg.auth_401_403.saturating_add(1);
            }
            ip_agg.total_sc_bytes = ip_agg.total_sc_bytes.saturating_add(sc);
            ip_agg.total_cs_bytes = ip_agg.total_cs_bytes.saturating_add(cs);
            if ip_agg.sample_ua.is_empty() && !ev.user_agent.is_empty() {
                ip_agg.sample_ua = ev.user_agent.chars().take(90).collect();
            }
        }

        // 5. User-Agent aggregation
        let ua_key = if ev.user_agent.trim().is_empty() {
            String::from("(empty)")
        } else {
            ev.user_agent.trim().chars().take(110).collect()
        };
        if self.user_agents.contains_key(&ua_key) || self.user_agents.len() < 4096 {
            *self.user_agents.entry(ua_key).or_insert(0) += 1;
        }

        // 6. Error group aggregation (`URI × sc-status × sc-substatus × sc-win32-status`)
        if is_err {
            let key = (uri_key.clone(), status, ev.http_substatus, ev.win32_status);
            if self.error_groups.contains_key(&key) || self.error_groups.len() < MAX_ERROR_GROUPS {
                let eg = self.error_groups.entry(key).or_default();
                eg.count = eg.count.saturating_add(1);
                if !ip.is_empty() && eg.unique_ips.len() < 1024 {
                    eg.unique_ips.insert(ip.to_string());
                }
            }
        }

        // 7. Bounded Top-50 slowest requests & Top-20 large downloads / uploads
        let make_row = || WebSlowOrLargeRequest {
            timestamp_display: if ev.timestamp_ms > 0 {
                unix_ms_to_offset_iso(ev.timestamp_ms, self.tz_offset_min)
            } else {
                String::from("-")
            },
            client_ip: ip.to_string(),
            proxy_ip: ev.proxy_ip.clone(),
            method: ev.http_method.clone(),
            uri: ev.http_uri.clone(),
            query_excerpt: ev.http_query.chars().take(100).collect(),
            status,
            win32_status: ev.win32_status,
            sc_bytes: sc,
            cs_bytes: cs,
            time_taken_ms: tt.unwrap_or(0),
            source_pointer: format!("{}:{}", short_file(&ev.source_file), ev.source_pointer),
        };

        if let Some(ms) = tt {
            if ms > 0 {
                insert_top_k(&mut self.slow_requests, 50, make_row(), |r| r.time_taken_ms);
            }
        }
        if sc >= 100_000 {
            insert_top_k(&mut self.large_downloads, self.top_n, make_row(), |r| r.sc_bytes);
        }
        if cs >= 50_000 {
            insert_top_k(&mut self.large_uploads, self.top_n, make_row(), |r| r.cs_bytes);
        }
    }

    #[must_use]
    pub fn finalize(self) -> WebOperationalStats {
        let total_f = self.total_requests.max(1) as f64;
        let to_url_stat = |(uri, agg): (&String, &UrlAgg)| WebUrlHitStat {
            uri: uri.clone(),
            hits: agg.hits,
            pct_of_total: (agg.hits as f64 * 100.0) / total_f,
            unique_ips: agg.unique_ips.len() as u64,
            error_hits: agg.error_hits,
            total_sc_bytes: agg.total_sc_bytes,
            total_cs_bytes: agg.total_cs_bytes,
            avg_time_ms: if agg.time_samples > 0 {
                agg.total_time_ms as f64 / agg.time_samples as f64
            } else {
                0.0
            },
            min_time_ms: agg.min_time_ms,
            max_time_ms: agg.max_time_ms,
        };

        let mut all_urls: Vec<WebUrlHitStat> = self.urls.iter().map(to_url_stat).collect();
        all_urls.sort_by(|a, b| b.hits.cmp(&a.hits).then_with(|| a.uri.cmp(&b.uri)));
        let top_urls: Vec<WebUrlHitStat> = all_urls.iter().take(self.top_n).cloned().collect();

        let top_dynamic_urls: Vec<WebUrlHitStat> = all_urls
            .iter()
            .filter(|u| is_dynamic_script_uri(&u.uri))
            .take(self.top_n)
            .cloned()
            .collect();

        let mut avg_slow: Vec<WebUrlHitStat> = all_urls
            .into_iter()
            .filter(|u| u.avg_time_ms > 0.0)
            .collect();
        avg_slow.sort_by(|a, b| {
            b.avg_time_ms
                .partial_cmp(&a.avg_time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.max_time_ms.cmp(&a.max_time_ms))
        });
        avg_slow.truncate(self.top_n);

        let hourly: Vec<WebHourlyBucket> = self
            .hourly
            .into_iter()
            .map(|(hour_label, h)| WebHourlyBucket {
                hour_label,
                total_requests: h.total_requests,
                unique_client_ips: h.unique_ips.len() as u64,
                err_4xx: h.err_4xx,
                err_5xx: h.err_5xx,
                avg_time_all_ms: if h.time_all_n > 0 {
                    h.time_all_sum as f64 / h.time_all_n as f64
                } else {
                    0.0
                },
                avg_time_ok_ms: if h.time_ok_n > 0 {
                    h.time_ok_sum as f64 / h.time_ok_n as f64
                } else {
                    0.0
                },
                avg_time_err_ms: if h.time_err_n > 0 {
                    h.time_err_sum as f64 / h.time_err_n as f64
                } else {
                    0.0
                },
                total_sc_bytes: h.total_sc_bytes,
                total_cs_bytes: h.total_cs_bytes,
            })
            .collect();

        let sc_total_f = self.total_sc_bytes.max(1) as f64;
        let time_total_f = self.time_sum_ms.max(1) as f64;
        let mut by_extension: Vec<WebExtensionStat> = self
            .extensions
            .into_iter()
            .map(|(extension, e)| WebExtensionStat {
                extension,
                hits: e.hits,
                total_sc_bytes: e.total_sc_bytes,
                pct_sc_bytes: (e.total_sc_bytes as f64 * 100.0) / sc_total_f,
                total_cs_bytes: e.total_cs_bytes,
                total_time_ms: e.total_time_ms,
                pct_time_taken: (e.total_time_ms as f64 * 100.0) / time_total_f,
            })
            .collect();
        by_extension.sort_by(|a, b| {
            b.total_sc_bytes
                .cmp(&a.total_sc_bytes)
                .then_with(|| b.total_time_ms.cmp(&a.total_time_ms))
                .then_with(|| b.hits.cmp(&a.hits))
        });
        by_extension.truncate(30);

        let mut top_client_ips: Vec<WebClientIpStat> = self
            .client_ips
            .into_iter()
            .map(|(client_ip, a)| WebClientIpStat {
                is_private: is_private_or_loopback_ip(&client_ip),
                client_ip,
                hits: a.hits,
                unique_uris: a.unique_uris.len() as u64,
                err_4xx: a.err_4xx,
                err_5xx: a.err_5xx,
                auth_401_403: a.auth_401_403,
                total_sc_bytes: a.total_sc_bytes,
                total_cs_bytes: a.total_cs_bytes,
                sample_ua: a.sample_ua,
            })
            .collect();
        top_client_ips.sort_by_key(|a| std::cmp::Reverse(a.hits));
        top_client_ips.truncate(self.top_n);

        let mut top_user_agents: Vec<(String, u64)> = self.user_agents.into_iter().collect();
        top_user_agents.sort_by_key(|a| std::cmp::Reverse(a.1));
        top_user_agents.truncate(self.top_n);

        let mut status_distribution: Vec<WebStatusCodeStat> = self
            .status_counts
            .into_iter()
            .map(|(status_code, count)| {
                let (en, ko) = describe_http_status(status_code);
                WebStatusCodeStat {
                    status_code,
                    count,
                    pct: (count as f64 * 100.0) / total_f,
                    meaning_en: en.to_string(),
                    meaning_ko: ko.to_string(),
                }
            })
            .collect();
        status_distribution.sort_by_key(|a| std::cmp::Reverse(a.count));

        let mut all_errors: Vec<WebErrorGroupStat> = self
            .error_groups
            .into_iter()
            .map(|((uri, sc_status, sc_substatus, win32_status), g)| WebErrorGroupStat {
                uri,
                sc_status,
                sc_substatus,
                win32_status,
                win32_meaning: win32_status
                    .map(|c| describe_win32_status(c).to_string())
                    .unwrap_or_default(),
                count: g.count,
                unique_ips: g.unique_ips.len() as u64,
            })
            .collect();
        all_errors.sort_by_key(|a| std::cmp::Reverse(a.count));

        let top_auth_failures: Vec<WebErrorGroupStat> = all_errors
            .iter()
            .filter(|e| matches!(e.sc_status, 401 | 403))
            .take(30)
            .cloned()
            .collect();
        all_errors.truncate(50);

        WebOperationalStats {
            total_requests: self.total_requests,
            unique_client_ips: self.unique_ips.len() as u64,
            total_sc_bytes: self.total_sc_bytes,
            total_cs_bytes: self.total_cs_bytes,
            total_4xx: self.total_4xx,
            total_5xx: self.total_5xx,
            total_auth_failures: self.total_auth_failures,
            avg_time_taken_ms: if self.time_count > 0 {
                self.time_sum_ms as f64 / self.time_count as f64
            } else {
                0.0
            },
            max_time_taken_ms: self.max_time_ms,
            top_urls,
            top_dynamic_urls,
            hourly,
            by_extension,
            top_client_ips,
            top_user_agents,
            status_distribution,
            top_errors: all_errors,
            top_auth_failures,
            top_avg_slow_urls: avg_slow,
            top_single_slow_requests: self.slow_requests,
            top_large_downloads: self.large_downloads,
            top_large_uploads: self.large_uploads,
        }
    }
}

// =============================================================================
// HTTP.sys Kernel Error Log (HTTPERR) Streaming Accumulator + Detector
// =============================================================================

#[derive(Default)]
struct HttpErrHourAgg {
    total: u64,
    unique_ips: BTreeSet<String>,
    reasons: BTreeMap<String, u64>,
}

/// Streaming accumulator & anomaly detector for Windows `HTTPERR\httperr*.log` kernel logs.
pub struct HttpErrAccumulator {
    tz_offset_min: i32,
    total_errors: u64,
    unique_ips: BTreeSet<String>,
    app_pool_drop_count: u64,
    malformed_probe_count: u64,
    slow_timer_count: u64,
    reason_counts: BTreeMap<String, (u64, BTreeSet<String>)>,
    queue_counts: BTreeMap<String, u64>,
    ip_reason_counts: BTreeMap<String, (u64, BTreeMap<String, u64>)>,
    hourly: BTreeMap<String, HttpErrHourAgg>,
    samples: Vec<HttpErrSampleEvent>,
    alerted_ips: BTreeSet<String>,
    app_pool_alerted: bool,
}

impl HttpErrAccumulator {
    #[must_use]
    pub fn new(tz_offset_min: i32) -> Self {
        Self {
            tz_offset_min,
            total_errors: 0,
            unique_ips: BTreeSet::new(),
            app_pool_drop_count: 0,
            malformed_probe_count: 0,
            slow_timer_count: 0,
            reason_counts: BTreeMap::new(),
            queue_counts: BTreeMap::new(),
            ip_reason_counts: BTreeMap::new(),
            hourly: BTreeMap::new(),
            samples: Vec::new(),
            alerted_ips: BTreeSet::new(),
            app_pool_alerted: false,
        }
    }

    pub fn ingest(&mut self, ev: &OnPremEvent, findings: &mut Vec<ForensicFinding>) {
        if ev.domain != Some(LogDomain::HttpErr) {
            return;
        }
        self.total_errors = self.total_errors.saturating_add(1);
        let ip = ev.source_ip.trim();
        if !ip.is_empty() && self.unique_ips.len() < 50_000 {
            self.unique_ips.insert(ip.to_string());
        }
        let reason = if ev.httperr_reason.is_empty() {
            String::from("Unknown")
        } else {
            ev.httperr_reason.clone()
        };
        let reason_low = reason.to_ascii_lowercase();

        let is_app_pool = reason_low.contains("queuefull")
            || reason_low.contains("appoffline")
            || reason_low.contains("appshutdown")
            || reason_low.contains("apppool")
            || reason_low.contains("abandoned_by_reqqueue");
        let is_malformed = reason_low.contains("badrequest")
            || reason_low.contains("header")
            || reason_low.contains("hostname")
            || reason_low.contains("verb")
            || reason_low.contains("url")
            || reason_low.contains("fieldlength")
            || reason_low.contains("requestlength")
            || reason_low.contains("contentlength")
            || reason_low.contains("lengthrequired")
            || reason_low.contains("number");
        let is_slow_timer = reason_low.contains("timer_headerwait")
            || reason_low.contains("timer_minbytespersecond")
            || reason_low.contains("timer_entitybody")
            || reason_low.contains("timer_connectionidle")
            || reason_low.contains("connections_refused")
            || reason_low.contains("connection_dropped_list_full");

        if is_app_pool {
            self.app_pool_drop_count += 1;
        }
        if is_malformed {
            self.malformed_probe_count += 1;
        }
        if is_slow_timer {
            self.slow_timer_count += 1;
        }

        let r_entry = self.reason_counts.entry(reason.clone()).or_default();
        r_entry.0 += 1;
        if !ip.is_empty() && r_entry.1.len() < 2048 {
            r_entry.1.insert(ip.to_string());
        }

        if !ev.httperr_queue.is_empty() {
            *self.queue_counts.entry(ev.httperr_queue.clone()).or_insert(0) += 1;
        }

        if !ip.is_empty() && (self.ip_reason_counts.contains_key(ip) || self.ip_reason_counts.len() < 10_000) {
            let ip_e = self.ip_reason_counts.entry(ip.to_string()).or_default();
            ip_e.0 += 1;
            *ip_e.1.entry(reason.clone()).or_insert(0) += 1;

            if is_malformed && ip_e.0 >= 5 && self.alerted_ips.insert(format!("mal:{ip}")) {
                findings.push(make_finding(
                    ev,
                    "HTTPERR-EXPLOIT-001",
                    LogDomain::HttpErr,
                    Severity::High,
                    format!("HTTPERR ({reason})"),
                    format!("IP {ip} -> {} ({} errors)", ev.computer, ip_e.0),
                    format!(
                        "Client IP `{ip}` triggered repeated HTTP.sys kernel rejections (`{reason}`, {} hits) on `{}` — possible HTTP Request Smuggling, CVE-2015-1635/CVE-2022-21907 probe, or malformed exploit fuzzing.",
                        ip_e.0, ev.computer
                    ),
                    format!(
                        "출발지 IP `{ip}`에서 `{}` 서버의 HTTP.sys 커널 수준 거부(`{reason}`, {}회)가 집중 발생했습니다. HTTP Request Smuggling, HTTP.sys 취약점(CVE-2015-1635/CVE-2022-21907) 스캔 또는 비정상 익스플로잇 퍼징 시도 가능성이 높습니다.",
                        ev.computer, ip_e.0
                    ),
                ));
            } else if is_slow_timer
                && !reason_low.contains("connectionidle")
                && ip_e.0 >= 10
                && self.alerted_ips.insert(format!("dos:{ip}"))
            {
                findings.push(make_finding(
                    ev,
                    "HTTPERR-DOS-002",
                    LogDomain::HttpErr,
                    Severity::High,
                    format!("HTTPERR ({reason})"),
                    format!("IP {ip} ({} timeouts)", ip_e.0),
                    format!(
                        "Client IP `{ip}` caused repeated HTTP.sys slow-connection timeouts (`{reason}`, {} hits) — Slowloris / Slow-POST DoS indicator.",
                        ip_e.0
                    ),
                    format!(
                        "출발지 IP `{ip}`에서 HTTP.sys 저속 연결 타임아웃(`{reason}`, {}회)이 반복 발생했습니다. Slowloris 또는 Slow-POST 서비스 거부(DoS) 공격 징후입니다.",
                        ip_e.0
                    ),
                ));
            }
        }

        if is_app_pool && self.app_pool_drop_count >= 5 && !self.app_pool_alerted {
            self.app_pool_alerted = true;
            findings.push(make_finding(
                ev,
                "HTTPERR-APPPOOL-003",
                LogDomain::HttpErr,
                Severity::High,
                format!("HTTPERR ({reason})"),
                if ev.httperr_queue.is_empty() {
                    ev.computer.clone()
                } else {
                    ev.httperr_queue.clone()
                },
                format!(
                    "HTTP.sys recorded {} AppPool/RequestQueue drops (`{reason}`, queue `{}`) — check for exploit-induced w3wp.exe crash or severe saturation.",
                    self.app_pool_drop_count, ev.httperr_queue
                ),
                format!(
                    "HTTP.sys 커널에서 응용 프로그램 풀/요청 큐 강제 드롭(`{reason}`, 큐 `{}`)이 {}회 누적되었습니다. 익스플로잇으로 인한 w3wp.exe 워커 프로세스 크래시 또는 심각한 트래픽 포화 여부를 즉시 확인하세요.",
                    ev.httperr_queue, self.app_pool_drop_count
                ),
            ));
        }

        if ev.timestamp_ms > 0 {
            let hour_key = unix_ms_to_offset_hour_key(ev.timestamp_ms, self.tz_offset_min);
            let h = self.hourly.entry(hour_key).or_default();
            h.total += 1;
            if !ip.is_empty() && h.unique_ips.len() < 1024 {
                h.unique_ips.insert(ip.to_string());
            }
            *h.reasons.entry(reason.clone()).or_insert(0) += 1;
        }

        if self.samples.len() < MAX_HTTPERR_SAMPLES {
            self.samples.push(HttpErrSampleEvent {
                timestamp_display: if ev.timestamp_ms > 0 {
                    unix_ms_to_offset_iso(ev.timestamp_ms, self.tz_offset_min)
                } else {
                    String::from("-")
                },
                client_ip: ip.to_string(),
                server_ip_port: ev.computer.clone(),
                method: ev.http_method.clone(),
                uri: ev.http_uri.clone(),
                status: ev
                    .http_status
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| String::from("-")),
                reason,
                queue_name: ev.httperr_queue.clone(),
                source_pointer: format!("{}:{}", short_file(&ev.source_file), ev.source_pointer),
            });
        }
    }

    #[must_use]
    pub fn finalize(self) -> HttpErrStats {
        let total_f = self.total_errors.max(1) as f64;
        let mut by_reason: Vec<HttpErrReasonStat> = self
            .reason_counts
            .into_iter()
            .map(|(reason, (count, ips))| {
                let (sev, en, ko) = describe_httperr_reason(&reason);
                HttpErrReasonStat {
                    reason,
                    count,
                    pct: (count as f64 * 100.0) / total_f,
                    unique_ips: ips.len() as u64,
                    severity_hint: sev.to_string(),
                    explanation_en: en.to_string(),
                    explanation_ko: ko.to_string(),
                }
            })
            .collect();
        by_reason.sort_by_key(|a| std::cmp::Reverse(a.count));

        let mut by_queue: Vec<(String, u64)> = self.queue_counts.into_iter().collect();
        by_queue.sort_by_key(|a| std::cmp::Reverse(a.1));

        let mut top_client_ips: Vec<(String, u64, String)> = self
            .ip_reason_counts
            .into_iter()
            .map(|(ip, (count, reasons))| {
                let top_r = reasons
                    .into_iter()
                    .max_by_key(|(_, c)| *c)
                    .map(|(r, _)| r)
                    .unwrap_or_default();
                (ip, count, top_r)
            })
            .collect();
        top_client_ips.sort_by_key(|a| std::cmp::Reverse(a.1));
        top_client_ips.truncate(30);

        let hourly: Vec<HttpErrHourlyBucket> = self
            .hourly
            .into_iter()
            .map(|(hour_label, h)| {
                let top_reason = h
                    .reasons
                    .into_iter()
                    .max_by_key(|(_, c)| *c)
                    .map(|(r, _)| r)
                    .unwrap_or_default();
                HttpErrHourlyBucket {
                    hour_label,
                    total_errors: h.total,
                    unique_ips: h.unique_ips.len() as u64,
                    top_reason,
                }
            })
            .collect();

        HttpErrStats {
            total_errors: self.total_errors,
            unique_client_ips: self.unique_ips.len() as u64,
            app_pool_drop_count: self.app_pool_drop_count,
            malformed_probe_count: self.malformed_probe_count,
            slow_timer_count: self.slow_timer_count,
            by_reason,
            by_queue,
            top_client_ips,
            hourly,
            samples: self.samples,
        }
    }
}

fn insert_top_k<T, F>(list: &mut Vec<T>, k: usize, item: T, key_fn: F)
where
    F: Fn(&T) -> u64,
{
    let val = key_fn(&item);
    if list.len() >= k {
        if let Some(last) = list.last() {
            if val <= key_fn(last) {
                return;
            }
        }
    }
    list.push(item);
    list.sort_by_key(|a| std::cmp::Reverse(key_fn(a)));
    if list.len() > k {
        list.truncate(k);
    }
}

fn short_file(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

#[must_use]
pub fn extract_url_extension(uri: &str) -> String {
    let base = uri.split('?').next().unwrap_or(uri);
    let last_seg = base.rsplit('/').next().unwrap_or("");
    if let Some((_, ext)) = last_seg.rsplit_once('.') {
        if !ext.is_empty() && ext.len() <= 12 && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
            return format!(".{}", ext.to_ascii_lowercase());
        }
    }
    String::from("(none/dir)")
}

#[must_use]
pub fn is_dynamic_script_uri(uri: &str) -> bool {
    let low = uri.to_ascii_lowercase();
    matches!(
        extract_url_extension(&low).as_str(),
        ".asp" | ".aspx" | ".ashx" | ".asmx" | ".axd" | ".php" | ".jsp" | ".jspx" | ".svc" | ".cgi"
    )
}

#[must_use]
pub fn describe_http_status(code: u16) -> (&'static str, &'static str) {
    match code {
        200 => ("OK — Successful response", "정상 응답 (OK)"),
        201 => ("Created", "리소스 생성 완료"),
        204 => ("No Content", "본문 없음 (정상)"),
        206 => ("Partial Content (Range download)", "부분 응답 (대용량 분할 전송)"),
        301 => ("Moved Permanently", "영구 리디렉션"),
        302 | 307 => ("Temporary Redirect", "임시 리디렉션"),
        304 => ("Not Modified (Cached)", "캐시 응답 (변경 없음)"),
        400 => ("Bad Request — Malformed syntax/header", "잘못된 요청 (비정상 문법·헤더 — 스캔/익스플로잇 확인)"),
        401 => ("Unauthorized — Authentication failed", "인증 실패 (401 — 패스워드 스프레이/계정 오류 확인)"),
        403 => ("Forbidden — Access denied", "접근 거부 (403 — 권한 차단/WAF 차단/디렉터리 탐색)"),
        404 => ("Not Found — Missing resource/scan", "리소스 없음 (404 — 깨진 링크 또는 웹셸·경로 스캐닝)"),
        405 => ("Method Not Allowed", "허용되지 않은 HTTP 메서드 (405 — PUT/DELETE/PROPFIND 탐색)"),
        413 => ("Payload Too Large", "요청 본문 크기 초과 (413 — 대용량 업로드 시도)"),
        429 => ("Too Many Requests (Rate limited)", "과다 요청 제한 (429)"),
        500 => ("Internal Server Error — App/exploit crash", "내부 서버 오류 (500 — 앱 장애 또는 익스플로잇 예외)"),
        502 => ("Bad Gateway — Upstream proxy failure", "게이트웨이 오류 (502 — 백엔드/Exchange 응답 실패)"),
        503 => ("Service Unavailable — AppPool/Queue full", "서비스 불가 (503 — AppPool 중단 또는 요청 큐 포화)"),
        504 => ("Gateway Timeout", "게이트웨이 시간 초과 (504)"),
        _ if (200..300).contains(&code) => ("2xx Success", "2xx 정상 응답"),
        _ if (300..400).contains(&code) => ("3xx Redirection", "3xx 리디렉션"),
        _ if (400..500).contains(&code) => ("4xx Client Error", "4xx 클라이언트 오류"),
        _ if code >= 500 => ("5xx Server Error", "5xx 서버 오류"),
        _ => ("Other", "기타"),
    }
}

#[must_use]
pub fn describe_win32_status(code: u32) -> &'static str {
    match code {
        0 => "0 (ERROR_SUCCESS / 정상)",
        2 => "2 (ERROR_FILE_NOT_FOUND / 파일 없음)",
        3 => "3 (ERROR_PATH_NOT_FOUND / 경로 없음)",
        5 => "5 (ERROR_ACCESS_DENIED / NTFS·권한 접근 거부)",
        32 => "32 (ERROR_SHARING_VIOLATION / 파일 잠금 충돌)",
        64 => "64 (ERROR_NETNAME_DELETED / 응답 완료 전 클라이언트 강제 연결 끊김)",
        121 => "121 (ERROR_SEM_TIMEOUT / 세마포어·백엔드 타임아웃)",
        995 => "995 (ERROR_OPERATION_ABORTED / 스레드 종료 또는 AppPool 재시작으로 I/O 중단)",
        1229 => "1229 (ERROR_CONNECTION_INVALID / 비정상 네트워크 연결 종료)",
        1236 => "1236 (ERROR_CONNECTION_ABORTED / 로컬 시스템에 의해 네트워크 연결 중단)",
        1326 => "1326 (ERROR_LOGON_FAILURE / 계정 또는 암호 불일치)",
        1330 => "1330 (ERROR_PASSWORD_EXPIRED / 암호 만료)",
        1331 => "1331 (ERROR_ACCOUNT_DISABLED / 비활성화된 계정)",
        1909 => "1909 (ERROR_ACCOUNT_LOCKED_OUT / 계정 잠금 상태)",
        _ => "Win32 status (MSDN Error Code 확인)",
    }
}

#[must_use]
pub fn describe_httperr_reason(reason: &str) -> (&'static str, &'static str, &'static str) {
    let low = reason.to_ascii_lowercase();
    if low.contains("queuefull") {
        (
            "HIGH",
            "AppPool request queue exceeded limit (503) — traffic flood, hung worker threads, or DoS.",
            "AppPool 요청 큐 한도 초과(503) — 트래픽 폭주, 워커 스레드 행(Hang) 또는 DoS 공격 징후입니다.",
        )
    } else if low.contains("appoffline")
        || low.contains("appshutdown")
        || low.contains("apppool")
        || low.contains("abandoned_by_reqqueue")
    {
        (
            "HIGH",
            "Worker process (w3wp.exe) crashed, recycled, or was offline — check for exploit crash or Rapid-Fail Protection.",
            "IIS 워커 프로세스(w3wp.exe) 크래시·재시작·중단으로 연결이 강제 파기되었습니다. 익스플로잇 크래시 또는 장애 여부를 확인하세요.",
        )
    } else if low.contains("badrequest")
        || low.contains("header")
        || low.contains("hostname")
        || low.contains("verb")
        || low.contains("url")
        || low.contains("fieldlength")
        || low.contains("requestlength")
        || low.contains("contentlength")
        || low.contains("number")
    {
        (
            "HIGH",
            "Kernel HTTP.sys rejected malformed HTTP syntax/headers — common in HTTP Request Smuggling, CVE-2015-1635/CVE-2022-21907 probes, or vulnerability scanners.",
            "HTTP.sys 커널이 비정상 HTTP 문법·헤더를 차단했습니다. HTTP Request Smuggling, HTTP.sys 취약점(CVE-2015-1635/CVE-2022-21907) 탐색 또는 스캐너 퍼징 흔적입니다.",
        )
    } else if low.contains("timer_headerwait")
        || low.contains("timer_minbytespersecond")
        || low.contains("timer_entitybody")
    {
        (
            "HIGH",
            "Client held connection open while sending headers/body abnormally slowly — classic Slowloris / Slow-POST DoS indicator.",
            "클라이언트가 헤더/본문을 극도로 느리게 전송하다 타임아웃되었습니다. 전형적인 Slowloris / Slow-POST DoS 공격 징후입니다.",
        )
    } else if low.contains("timer_connectionidle") {
        (
            "LOW",
            "Keep-Alive idle connection timed out (normal if low volume; investigate if flooding connection table).",
            "Keep-Alive 유휴 연결 타임아웃입니다(소량은 정상, 대량 집중 시 연결 고갈 DoS 확인).",
        )
    } else if low.contains("client_reset")
        || low.contains("connection_dropped")
        || low.contains("connections_refused")
    {
        (
            "MEDIUM",
            "TCP connection was reset or dropped at kernel layer (client disconnect, LB health check, or SYN/connection flood).",
            "커널 계층에서 TCP 연결이 리셋/드롭되었습니다(클라이언트 끊김, 로드밸런서 헬스체크, 또는 연결 폭주).",
        )
    } else {
        (
            "INFO",
            "HTTP.sys kernel-level error event (inspect URI, status, and source IP frequency).",
            "HTTP.sys 커널 수준 오류 이벤트입니다(URI·상태코드·출발지 IP 빈도를 함께 확인하세요).",
        )
    }
}
