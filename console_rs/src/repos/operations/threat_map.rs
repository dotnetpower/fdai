// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Real-time Threat Detection Map repository (`GET /api/v1/operations/threat-map`).
//!
//! Combines bounded read-only PostgreSQL queries across:
//! 1. `ontology_finding` LEFT JOIN `ontology_resource` (open security and exposure findings of FDAI's own rules,
//!    Defender for Cloud, Azure Policy and the attack paths from code + real Azure regions)
//! 2. `ontology_resource` regional inventory aggregation (real observed Azure region hubs)
//! 3. `audit_log` (real T0/T1/T2 control-loop evaluation & review counts + recent history)
//! 4. `state_kv` (`runtime:code-security-issues:*` & `runtime:analyzer-finding-current:*`)
//!
//! Truthfulness invariants:
//! - Never fabricates external attacker IPs or foreign geo origins when `source_ip` is absent.
//! - Distinguishes `live_trajectory` (observed external source) vs `exposure_surface` (cloud/code exposure).
//! - Filters by subscription before any limit, and counts everything before it shortens the event list.
//! - Returns fail-closed `not-measured` when PostgreSQL is unconfigured or unreachable.

use crate::db::{cell_i64, cell_str, DbHandle};
use fdai_adapter_postgres::pg_quote_literal;
use fdai_domain_core::subscription_security_shield::global_geo_catalog::{
    resolve_csp_or_country_geo, GlobalGeoLocation,
};
use fdai_domain_core::subscription_security_shield::offline_geoip::{
    parse_offline_geoip_csv, resolve_ip_offline_with_overrides, GeoPrefixOverride,
    OfflineGeoResolution,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use super::part1_parse_json_cell::parse_json_cell;

static OFFLINE_GEOIP_OVERRIDES: OnceLock<(Vec<GeoPrefixOverride>, bool)> = OnceLock::new();

fn cached_geoip_overrides() -> &'static (Vec<GeoPrefixOverride>, bool) {
    OFFLINE_GEOIP_OVERRIDES.get_or_init(|| {
        let Some(path) = std::env::var("FDAI_OFFLINE_GEOIP_PATH")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            return (Vec::new(), false);
        };
        match std::fs::read_to_string(&path) {
            Ok(raw) => {
                let parsed = parse_offline_geoip_csv(&raw);
                let loaded = !parsed.is_empty();
                (parsed, loaded)
            }
            Err(_) => (Vec::new(), false),
        }
    })
}

/// Resolves an IPv4 / IPv6-mapped-IPv4 string 100% offline with zero network calls.
pub(crate) fn resolve_offline_geo(raw_ip: &str) -> OfflineGeoResolution {
    let (overrides, _) = cached_geoip_overrides();
    resolve_ip_offline_with_overrides(raw_ip, overrides)
}

pub(crate) fn offline_geoip_custom_csv_loaded() -> bool {
    cached_geoip_overrides().1
}

/// Resolves any cloud provider region (Azure, AWS, GCP, OCI, Alibaba, Tencent, Huawei,
/// Yandex, Korean CSP, On-Prem) OR any ISO-3166 country/city (English or Korean, incl. CN/RU).
pub(crate) fn resolve_geo_location(raw: &str) -> GlobalGeoLocation {
    resolve_csp_or_country_geo(raw)
}

/// Backward-compatible alias delegating to the global multi-CSP & country catalog.
pub(crate) fn azure_region_coords(raw: &str) -> GlobalGeoLocation {
    resolve_geo_location(raw)
}

/// Deterministic classification into the 4 Console threat categories without fabricating data.
pub(crate) fn classify_threat_category(rule_id: &str, category: &str, text: &str) -> &'static str {
    let hay = format!(
        "{} {} {}",
        rule_id.to_ascii_lowercase(),
        category.to_ascii_lowercase(),
        text.to_ascii_lowercase()
    );
    if hay.contains("ddos")
        || hay.contains("syn-flood")
        || hay.contains("syn_flood")
        || hay.contains("udp-flood")
        || hay.contains("udp_flood")
        || hay.contains("http-flood")
        || hay.contains("http_flood")
        || hay.contains("volumetric")
        || hay.contains("amplification")
        || hay.contains("rate-limit")
        || hay.contains("rate_limit")
    {
        return "ddos";
    }
    if hay.contains("malware")
        || hay.contains("ransom")
        || hay.contains("cryptomin")
        || hay.contains("cryptojack")
        || hay.contains("xmrig")
        || hay.contains("coinhive")
        || hay.contains("botnet")
        || hay.contains("backdoor")
        || hay.contains("trojan")
        || hay.contains("malicious-image")
        || hay.contains("malicious_image")
        || hay.contains("infected-image")
        || hay.contains("trojan-image")
        || hay.contains("rogue-image")
    {
        return "malware";
    }
    if hay.contains("phish")
        || hay.contains("secret-store")
        || hay.contains("keyvault")
        || hay.contains("managed-identity")
        || hay.contains("token")
        || hay.contains("oauth")
        || hay.contains("credential")
        || hay.contains("entra")
        || hay.contains("rbac")
        || hay.contains("uami")
        || hay.contains("identity")
    {
        return "phishing";
    }
    "exploit"
}

fn infer_mitre_technique(rule_id: &str, cat: &str) -> &'static str {
    let r = rule_id.to_ascii_lowercase();
    if r.contains("private-endpoint") || r.contains("private-cluster") || r.contains("public") {
        return "T1190 · Public-Facing Exposure";
    }
    if r.contains("secret-store") || r.contains("keyvault") || r.contains("purge-protection") {
        return "T1552 · Unsecured Credentials / Vault Guard";
    }
    if r.contains("managed-identity") || r.contains("rbac") || r.contains("token") {
        return "T1078 · Cloud Identity & Privilege Surface";
    }
    if r.contains("diagnostic-settings") {
        return "T1562.008 · Cloud Log / Telemetry Visibility";
    }
    if r.contains("high-availability") {
        return "T1499 · Availability / Resilience Surface";
    }
    match cat {
        "malware" => "T1486 · Malware / Container Defense",
        "phishing" => "T1528 · Credential & Token Defense",
        "ddos" => "T1498 · Edge Availability Defense",
        _ => "T1190 · Cloud Exposure & Exploit Defense",
    }
}

fn infer_tier_and_agent(
    severity: &str,
    category: &str,
) -> (&'static str, &'static str, &'static str, &'static str) {
    let s = severity.trim().to_ascii_lowercase();
    if s == "critical" {
        return ("T2", "Forseti", "T2 담당자 검토", "T2 Operator Review");
    }
    if s == "high" || category.eq_ignore_ascii_case("security") {
        return ("T1", "Vidar", "T1 격리 검토", "T1 Review Draft");
    }
    ("T0", "Heimdall", "T0 규칙 관측", "T0 Rule Guard")
}

fn short_resource_name(resource_ref: &str, details: &Value) -> String {
    if let Some(n) = details.get("resource_name").and_then(Value::as_str) {
        let trimmed = n.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    resource_ref
        .rsplit('/')
        .find(|seg| !seg.is_empty())
        .unwrap_or("azure-resource")
        .to_string()
}

fn scope_prefix_for_subscription_id(sub: &str) -> String {
    let norm = sub.trim().to_ascii_lowercase();
    if norm.starts_with("scope-") && norm.len() > 6 {
        return norm;
    }
    let hex = crate::domains::agent_gateway::sha256_hex(&norm);
    format!("scope-{}", hex.get(..16).unwrap_or(&hex))
}

/// Drops a `scope-<hash>` name when the subscription ID it stands for is also in the set, so one
/// subscription is not counted twice.
fn distinct_subscriptions(subscriptions: BTreeSet<String>) -> Vec<String> {
    let hashes: BTreeSet<String> = subscriptions
        .iter()
        .filter(|s| !s.to_ascii_lowercase().starts_with("scope-"))
        .map(|s| scope_prefix_for_subscription_id(s))
        .collect();
    subscriptions
        .into_iter()
        .filter(|s| !hashes.contains(&s.to_ascii_lowercase()))
        .collect()
}

fn is_real_subscription_scope_token(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() || crate::repos::overview::is_unattributed_subscription_key(s) {
        return false;
    }
    let low = s.to_ascii_lowercase();
    if low.starts_with("scope-") && low.len() >= 14 {
        return true;
    }
    // Standard Azure subscription UUID (8-4-4-4-12 hex)
    let bytes = low.as_bytes();
    bytes.len() == 36
        && bytes[8] == b'-'
        && bytes[13] == b'-'
        && bytes[18] == b'-'
        && bytes[23] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
}

pub(crate) fn subscription_matches(event_sub: &str, filter: Option<&str>) -> bool {
    let Some(raw) = filter
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
    else {
        return true;
    };
    let f = raw.to_ascii_lowercase();
    let s = event_sub.trim().to_ascii_lowercase();
    if s == f || s.contains(&f) || f.contains(&s) {
        return true;
    }
    let f_scope = scope_prefix_for_subscription_id(&f);
    let s_scope = scope_prefix_for_subscription_id(&s);
    s == f_scope || s.starts_with(&format!("{f_scope}/")) || s_scope == f || s_scope == f_scope
}

#[derive(Default)]
struct HubAccumulator {
    region_key: String,
    code: &'static str,
    name: &'static str,
    provider: &'static str,
    country_code: &'static str,
    lon: f64,
    lat: f64,
    resource_count: i64,
    finding_count: i64,
    high_risk_count: i64,
    subscriptions: BTreeSet<String>,
    sample_resources: Vec<String>,
}

/// Detections per source that the page lists one by one. The totals count every one in scope.
const LISTED_FINDINGS: usize = 80;
const LISTED_LIVE_EVENTS: usize = 100;
const LISTED_CODE_ISSUES: usize = 40;

/// Rows whose region, category and severity are read for the breakdowns. The database counts the
/// total, so it stays right above these numbers.
const COUNTED_FINDINGS: usize = 5000;
const COUNTED_LIVE_EVENTS: usize = 2000;

fn cell_or_empty<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn is_high_risk(severity: &str) -> bool {
    matches!(severity.to_ascii_lowercase().as_str(), "critical" | "high")
}

fn active_filter(filter: Option<&str>) -> Option<&str> {
    filter
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("all"))
}

/// Open findings about security, worst first. FDAI's own rules carry a category, so reliability and
/// tag findings stay out. Defender for Cloud, Azure Policy and the attack paths from code carry
/// none and are security findings by their source.
fn open_security_findings_sql(subscription_filter: Option<&str>) -> String {
    let scope = active_filter(subscription_filter)
        .map(|sub| {
            format!(
                "AND {}",
                crate::repos::overview::resource_ref_scope_sql("f.resource_ref", sub)
            )
        })
        .unwrap_or_default();
    // fdai-ignore: fdai.rust.sql-format-string reason=scope is a predicate built from quoted literals
    format!(
        "SELECT f.id::text, f.rule_id, f.severity, f.state, \
         f.resource_ref, COALESCE(f.details::text, '{{}}'), \
         to_char(f.detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         COALESCE(NULLIF(r.properties->>'location',''), NULLIF(r.properties->>'region',''), NULLIF(f.details->>'location',''), ''), \
         COALESCE(NULLIF(r.properties->>'subscription_id',''), NULLIF(r.properties->>'subscription',''), split_part(f.resource_ref, '/', 1)), \
         count(*) OVER () \
         FROM ontology_finding f \
         LEFT JOIN ontology_resource r ON r.id = f.resource_ref \
         WHERE f.state = 'open' \
           AND ( \
             COALESCE(f.details->>'category','') IN ('security', 'intrusion', 'threat', 'vulnerability', 'identity') \
             OR f.details->>'source_provider' IN ('defender_for_cloud', 'azure_policy') \
             OR f.rule_id LIKE 'code_security.%' \
             OR f.rule_id LIKE 'secret-store.%' \
             OR f.rule_id LIKE 'kubernetes-cluster.private-%' \
             OR f.rule_id LIKE 'object-storage.private-%' \
           ) {scope} \
         ORDER BY CASE f.severity WHEN 'critical' THEN 0 WHEN 'high' THEN 1 WHEN 'medium' THEN 2 ELSE 3 END, f.detected_at DESC \
         LIMIT {COUNTED_FINDINGS}"
    )
}

/// Ingested threat events and security alerts, newest first, limited after the subscription filter.
/// The last column counts all of them. An alert names its subscription by id or by scope hash.
fn live_threat_events_sql(subscription_filter: Option<&str>) -> String {
    let scope = active_filter(subscription_filter)
        .map(|sub| {
            format!(
                "AND LOWER(value->>'subscription') IN ({}, {})",
                pg_quote_literal(&sub.to_ascii_lowercase()),
                pg_quote_literal(&scope_prefix_for_subscription_id(sub)),
            )
        })
        .unwrap_or_default();
    let security_alert = crate::repos::overview::security_alert_sql();
    // fdai-ignore: fdai.rust.sql-format-string reason=scope is a predicate built from quoted literals
    format!(
        "SELECT key, value::text, \
         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
         count(*) OVER () \
         FROM state_kv \
         WHERE (key LIKE 'runtime:threat-event:%' \
                OR (key LIKE 'runtime:operational-alert:%' AND {security_alert})) {scope} \
         ORDER BY updated_at DESC LIMIT {COUNTED_LIVE_EVENTS}"
    )
}

/// Counts of a complete event list, taken before the list is shortened for the screen.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct DetectionCounts {
    pub total: i64,
    pub resolved: i64,
    pub high_risk: i64,
    pub critical: i64,
    pub high_risk_resolved: i64,
}

impl DetectionCounts {
    pub(crate) fn of(events: &[Value]) -> Self {
        let mut counts = Self::default();
        for event in events {
            let severity = cell_or_empty(event, "severity");
            let high_risk = is_high_risk(severity);
            let resolved = cell_or_empty(event, "state").eq_ignore_ascii_case("resolved");
            counts.total += 1;
            counts.resolved += i64::from(resolved);
            counts.high_risk += i64::from(high_risk);
            counts.critical += i64::from(severity.eq_ignore_ascii_case("critical"));
            counts.high_risk_resolved += i64::from(high_risk && resolved);
        }
        counts
    }
}

/// The first detections of each source, in the given order.
fn listed_events(events: Vec<Value>) -> Vec<Value> {
    let (mut findings, mut code_issues, mut live) = (0, 0, 0);
    events
        .into_iter()
        .filter(|event| {
            let (seen, limit) = match event["source_table"].as_str() {
                Some("ontology_finding") => (&mut findings, LISTED_FINDINGS),
                Some("code_security") => (&mut code_issues, LISTED_CODE_ISSUES),
                _ => (&mut live, LISTED_LIVE_EVENTS),
            };
            *seen += 1;
            *seen <= limit
        })
        .collect()
}

/// Rows that a query with a `count(*) OVER ()` in column `total` left out.
fn rows_left_out(rows: &[Vec<Option<String>>], total: usize) -> i64 {
    let counted = rows.first().and_then(|row| cell_i64(row, total)).unwrap_or(0);
    (counted - rows.len() as i64).max(0)
}

/// Fetches real-time threat detection telemetry directly from PostgreSQL.
pub async fn fetch_threat_map(db: &DbHandle, subscription_filter: Option<&str>) -> Value {
    if !db.is_configured() {
        return db.not_measured(
            "operations",
            "/api/v1/operations/threat-map",
            "database_not_configured",
        );
    }

    // 1. Open security findings joined with the location of their resource
    let findings_sql = open_security_findings_sql(subscription_filter);

    // 2. Real observed Azure region distribution from ontology_resource
    let hubs_sql = concat!("SELECT COALESCE(NULLIF(properties->>'location',''), NULLIF(properties->>'region',''), 'unknown') AS loc, \
                    COALESCE(NULLIF(properties->>'subscription_id',''), NULLIF(properties->'properties'->>'subscriptionId',''), NULLIF(properties->>'subscription',''), CASE WHEN id LIKE 'scope-%' THEN split_part(id, '/', 1) WHEN id LIKE '/subscriptions/%' THEN split_part(id, '/', 3) ELSE '' END) AS sub, \
                    COUNT(*)::bigint \
                    FROM ontology_resource \
                    WHERE ", crate::repos::resource_kinds::counted_resource_sql!(), " \
                      AND (id LIKE 'scope-%' OR id LIKE '/subscriptions/%') \
                      AND COALESCE(properties->>'type', '') <> 'ResourceType' \
                    GROUP BY 1, 2 \
                    ORDER BY 3 DESC \
                    LIMIT 5000");

    // 3. Real T0/T1/T2 control-loop & HIL counts from audit_log (split by Shadow vs Enforced mode)
    let audit_counts_sql = "SELECT action_kind, COALESCE(NULLIF(mode,''), 'shadow'), COUNT(*)::bigint \
                            FROM audit_log \
                            WHERE action_kind IN ( \
                              'control_loop.t0_evaluate', 'control_loop.compliant', \
                              'control_loop.t1_evaluate', 'rca.hypothesis', \
                              'hil.requested', 'risk_gate.unified', 'hil.request.dispatch_unavailable' \
                            ) \
                            GROUP BY action_kind, 2";

    // 4. Recent containment/evaluation/HIL audit records for the evidence table
    let audit_recent_sql = "SELECT event_id::text, actor, action_kind, mode, \
                            COALESCE(entry::text, '{}'), \
                            to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                            FROM audit_log \
                            WHERE action_kind IN ( \
                              'hil.requested', 'risk_gate.unified', 'control_loop.t1_evaluate', \
                              'control_loop.t0_evaluate', 'rca.hypothesis' \
                            ) \
                            ORDER BY seq DESC \
                            LIMIT 12";

    // 6. Air-gapped real-time ingested threat telemetry events (L3/L4 DDoS, L7 HTTP Flood, WAF, Entra, XDR)
    let live_events_sql = live_threat_events_sql(subscription_filter);

    // 7. Latest 6-surface telemetry coverage snapshot from state_kv
    let coverage_sql = "SELECT value::text, \
                        to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                        FROM state_kv \
                        WHERE key = 'runtime:threat-surface-coverage:latest' \
                        LIMIT 1";

    let (
        findings_res,
        hubs_res,
        audit_cnt_res,
        audit_rec_res,
        cs_res,
        live_ev_res,
        cov_res,
        pending_res,
    ) = tokio::join!(
        db.query_single_readonly(&findings_sql),
        db.query_single_readonly(hubs_sql),
        db.query_single_readonly(audit_counts_sql),
        db.query_single_readonly(audit_recent_sql),
        super::fetch_code_issues(db),
        db.query_single_readonly(&live_events_sql),
        db.query_single_readonly(coverage_sql),
        // 8. Approval requests that a person can still decide, not the past ones in audit_log
        db.query_single_readonly(crate::repos::overview::HIL_PARK_PENDING_COUNT_SQL),
    );
    let hil_pending_count = pending_res
        .ok()
        .and_then(|r| r.rows.first().and_then(|row| cell_i64(row, 0)));

    let Ok(findings) = findings_res else {
        return db.not_measured(
            "operations",
            "/api/v1/operations/threat-map",
            "postgres_unreachable",
        );
    };

    let mut hub_map: BTreeMap<String, HubAccumulator> = BTreeMap::new();
    let mut all_subscriptions: BTreeSet<String> = BTreeSet::new();

    if let Ok(hubs) = hubs_res {
        for row in &hubs.rows {
            let loc_raw = cell_str(row, 0);
            let sub_raw = cell_str(row, 1);
            let cnt = cell_i64(row, 2).unwrap_or(0);
            if is_real_subscription_scope_token(&sub_raw) {
                all_subscriptions.insert(sub_raw.clone());
            }
            if !subscription_matches(&sub_raw, subscription_filter) {
                continue;
            }
            let norm_loc = loc_raw.trim().to_ascii_lowercase();
            if norm_loc.is_empty() || norm_loc == "unknown" {
                continue;
            }
            let geo = azure_region_coords(&norm_loc);
            let entry = hub_map
                .entry(geo.code.to_string())
                .or_insert_with(|| HubAccumulator {
                    region_key: norm_loc.clone(),
                    code: geo.code,
                    name: geo.display_name,
                    provider: geo.provider,
                    country_code: geo.country_code,
                    lon: geo.lon,
                    lat: geo.lat,
                    ..Default::default()
                });
            entry.resource_count += cnt;
            if !sub_raw.is_empty()
                && !crate::repos::overview::is_unattributed_subscription_key(&sub_raw)
            {
                entry.subscriptions.insert(sub_raw);
            }
        }
    }

    let mut events: Vec<Value> = Vec::new();
    let mut cat_counts: BTreeMap<&'static str, i64> =
        BTreeMap::from([("exploit", 0), ("malware", 0), ("phishing", 0), ("ddos", 0)]);
    let mut target_counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut vector_counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut source_counts: BTreeMap<String, i64> = BTreeMap::new();
    let mut finding_tier_counts = (0i64, 0i64, 0i64);

    for row in &findings.rows {
        let id = cell_str(row, 0);
        let rule_id = cell_str(row, 1);
        let severity = cell_str(row, 2);
        let state = cell_str(row, 3);
        let resource_ref = cell_str(row, 4);
        let details = parse_json_cell(row, 5);
        let detected_at = cell_str(row, 6);
        let loc_raw = cell_str(row, 7);
        let sub_raw = cell_str(row, 8);

        if is_real_subscription_scope_token(&sub_raw) {
            all_subscriptions.insert(sub_raw.clone());
        }
        if !subscription_matches(&sub_raw, subscription_filter) {
            continue;
        }

        let category = details
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or("security");
        let observation = details
            .get("observation")
            .and_then(Value::as_str)
            .unwrap_or(&rule_id);
        let resource_name = short_resource_name(&resource_ref, &details);
        let geo = azure_region_coords(if loc_raw.is_empty() {
            "global"
        } else {
            &loc_raw
        });
        let cat = classify_threat_category(&rule_id, category, observation);
        let mitre = infer_mitre_technique(&rule_id, cat);
        let (tier, agent, action_ko, action_en) = infer_tier_and_agent(&severity, category);

        // Resolve any real recorded source_ip 100% offline (zero external network/API calls).
        let source_ip = details
            .get("source_ip")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string);
        let geo_res = source_ip.as_deref().map(resolve_offline_geo);
        let origin_lon = geo_res.as_ref().and_then(|g| g.lon);
        let origin_lat = geo_res.as_ref().and_then(|g| g.lat);
        let origin_code = geo_res.as_ref().and_then(|g| g.country_code.clone());
        let origin_country = geo_res.as_ref().and_then(|g| g.country_name.clone());
        let origin_net_class = geo_res.as_ref().map(|g| g.network_class.as_str());
        let geo_precision = geo_res.as_ref().map(|g| g.precision);
        let telemetry_kind = if origin_lon.is_some() && origin_lat.is_some() {
            "live_trajectory"
        } else {
            "exposure_surface"
        };

        *cat_counts.entry(cat).or_insert(0) += 1;
        *target_counts
            .entry(geo.display_name.to_string())
            .or_insert(0) += 1;
        *vector_counts.entry(rule_id.clone()).or_insert(0) += 1;
        let origin_label = match (&origin_country, &source_ip) {
            (Some(country), Some(ip)) => format!("{country} ({ip})"),
            (None, Some(ip)) => ip.clone(),
            _ => format!(
                "ontology:{}",
                details
                    .get("evaluator")
                    .and_then(Value::as_str)
                    .unwrap_or("opa-rego")
            ),
        };
        *source_counts.entry(origin_label).or_insert(0) += 1;

        match tier {
            "T0" => finding_tier_counts.0 += 1,
            "T1" => finding_tier_counts.1 += 1,
            _ => finding_tier_counts.2 += 1,
        }

        let hub_entry = hub_map
            .entry(geo.code.to_string())
            .or_insert_with(|| HubAccumulator {
                region_key: if loc_raw.is_empty() {
                    String::from("global")
                } else {
                    loc_raw.to_ascii_lowercase()
                },
                code: geo.code,
                name: geo.display_name,
                provider: geo.provider,
                country_code: geo.country_code,
                lon: geo.lon,
                lat: geo.lat,
                ..Default::default()
            });
        hub_entry.finding_count += 1;
        hub_entry.high_risk_count += i64::from(is_high_risk(&severity));
        if !sub_raw.is_empty() {
            hub_entry.subscriptions.insert(sub_raw.clone());
        }
        if hub_entry.sample_resources.len() < 4
            && !hub_entry.sample_resources.contains(&resource_name)
        {
            hub_entry.sample_resources.push(resource_name.clone());
        }

        events.push(json!({
            "id": id,
            "detected_at": detected_at,
            "source_table": "ontology_finding",
            "telemetry_kind": telemetry_kind,
            "category": cat,
            "severity": severity,
            "state": state,
            "rule_id": rule_id,
            "vector": rule_id,
            "observation": observation,
            "mitre": mitre,
            "tier": tier,
            "agent": agent,
            "action_ko": action_ko,
            "action_en": action_en,
            "origin_ip": source_ip,
            "origin_code": origin_code,
            "origin_country": origin_country,
            "origin_lon": origin_lon,
            "origin_lat": origin_lat,
            "origin_network_class": origin_net_class,
            "geo_precision": geo_precision,
            "hub_code": geo.code,
            "hub_name": geo.display_name,
            "region": if loc_raw.is_empty() { "global" } else { loc_raw.as_str() },
            "dst_lon": geo.lon,
            "dst_lat": geo.lat,
            "subscription": sub_raw,
            "resource": resource_name,
            "resource_ref": resource_ref,
            "synthetic": false
        }));
    }

    // Merge real-time air-gapped ingested threat telemetry events from state_kv (`runtime:threat-event:*`)
    let mut live_ingested_events: Vec<Value> = Vec::new();
    let mut observed_surfaces: BTreeSet<String> = BTreeSet::new();
    let mut surface_counts: BTreeMap<String, i64> = BTreeMap::new();
    let uncounted_findings = rows_left_out(&findings.rows, 9);
    let posture_finding_count = findings.rows.len() as i64 + uncounted_findings;
    let mut uncounted_events = uncounted_findings;
    if posture_finding_count > 0 || !hub_map.is_empty() {
        observed_surfaces.insert(String::from("posture_ontology"));
        surface_counts.insert(String::from("posture_ontology"), posture_finding_count);
    }
    if let Ok(live_ev) = live_ev_res {
        uncounted_events += rows_left_out(&live_ev.rows, 3);
        for row in &live_ev.rows {
            let key = cell_str(row, 0);
            let mut parsed = parse_json_cell(row, 1);
            let updated_at = cell_str(row, 2);
            let Some(obj) = parsed.as_object_mut() else {
                continue;
            };
            let sub_raw = obj
                .get("subscription")
                .and_then(Value::as_str)
                .unwrap_or("local-airgapped")
                .to_string();
            if is_real_subscription_scope_token(&sub_raw) {
                all_subscriptions.insert(sub_raw.clone());
            }
            if !subscription_matches(&sub_raw, subscription_filter) {
                continue;
            }
            if obj
                .get("detected_at")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
            {
                obj.insert(String::from("detected_at"), json!(updated_at));
            }
            let surface = obj
                .get("surface")
                .and_then(Value::as_str)
                .unwrap_or("l7_waf_http")
                .to_string();
            observed_surfaces.insert(surface.clone());
            *surface_counts.entry(surface).or_insert(0) += 1;

            let region_raw = obj
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or("koreacentral")
                .to_string();
            let geo = azure_region_coords(&region_raw);
            if obj.get("dst_lon").and_then(Value::as_f64).is_none() {
                obj.insert(String::from("hub_code"), json!(geo.code));
                obj.insert(String::from("hub_name"), json!(geo.display_name));
                obj.insert(String::from("dst_lon"), json!(geo.lon));
                obj.insert(String::from("dst_lat"), json!(geo.lat));
            }

            let source_ip = obj
                .get("origin_ip")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string);
            if let Some(ref ip) = source_ip {
                if obj.get("origin_lon").and_then(Value::as_f64).is_none() {
                    let g = resolve_offline_geo(ip);
                    obj.insert(String::from("origin_code"), json!(g.country_code));
                    obj.insert(String::from("origin_country"), json!(g.country_name));
                    obj.insert(String::from("origin_lon"), json!(g.lon));
                    obj.insert(String::from("origin_lat"), json!(g.lat));
                    obj.insert(
                        String::from("origin_network_class"),
                        json!(g.network_class.as_str()),
                    );
                    obj.insert(String::from("geo_precision"), json!(g.precision));
                }
            }
            let has_coords = obj.get("origin_lon").and_then(Value::as_f64).is_some()
                && obj.get("origin_lat").and_then(Value::as_f64).is_some();
            obj.insert(
                String::from("telemetry_kind"),
                json!(if has_coords {
                    "live_trajectory"
                } else {
                    "exposure_surface"
                }),
            );
            obj.insert(String::from("synthetic"), json!(false));
            if obj
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
            {
                obj.insert(String::from("id"), json!(key));
            }

            let cat_str = obj
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("exploit");
            let cat_key: &'static str = match cat_str {
                "ddos" => "ddos",
                "malware" => "malware",
                "phishing" => "phishing",
                _ => "exploit",
            };
            *cat_counts.entry(cat_key).or_insert(0) += 1;
            let vec_label = obj
                .get("vector")
                .or_else(|| obj.get("rule_id"))
                .and_then(Value::as_str)
                .unwrap_or("live-threat")
                .to_string();
            *vector_counts.entry(vec_label).or_insert(0) += 1;
            let dst_name = obj
                .get("hub_name")
                .and_then(Value::as_str)
                .unwrap_or(geo.display_name)
                .to_string();
            *target_counts.entry(dst_name).or_insert(0) += 1;
            let origin_label = match (
                obj.get("origin_country").and_then(Value::as_str),
                source_ip.as_deref(),
            ) {
                (Some(c), Some(ip)) => format!("{c} ({ip})"),
                (None, Some(ip)) => ip.to_string(),
                _ => String::from("airgapped-ingest"),
            };
            *source_counts.entry(origin_label).or_insert(0) += 1;

            let hub_entry = hub_map
                .entry(geo.code.to_string())
                .or_insert_with(|| HubAccumulator {
                    region_key: region_raw.to_ascii_lowercase(),
                    code: geo.code,
                    name: geo.display_name,
                    provider: geo.provider,
                    country_code: geo.country_code,
                    lon: geo.lon,
                    lat: geo.lat,
                    ..Default::default()
                });
            hub_entry.finding_count += 1;
            hub_entry.high_risk_count += i64::from(is_high_risk(cell_or_empty(&parsed, "severity")));
            if !sub_raw.is_empty() {
                hub_entry.subscriptions.insert(sub_raw);
            }
            live_ingested_events.push(parsed);
        }
    }
    if !live_ingested_events.is_empty() {
        live_ingested_events.append(&mut events);
        events = live_ingested_events;
    }

    // Merge critical/high code-security issues from state_kv (if any exist)
    let mut cs_issue_count: i64 = 0;
    if let Some((issues, scanned)) = cs_res {
        if scanned {
            observed_surfaces.insert(String::from("code_security"));
        }
        // A repository belongs to no subscription, so its issues count only for all of them.
        if subscription_matches("repository", subscription_filter) {
            for issue in issues.iter().filter(|issue| !crate::repos::code_security_enterprise::is_settled(issue)) {
                let sev = cell_or_empty(issue, "severity").to_ascii_lowercase();
                if !is_high_risk(&sev) {
                    continue;
                }
                let repo_name = match cell_or_empty(issue, "repo") {
                    "" => "repository",
                    name => name,
                };
                let updated_at = cell_or_empty(issue, "observed_at");
                cs_issue_count += 1;
                let iid = issue
                    .get("issue_id")
                    .and_then(Value::as_str)
                    .unwrap_or("cs-issue")
                    .to_string();
                let title = ["title", "sarif_title", "rule_id"]
                    .iter()
                    .map(|name| cell_or_empty(issue, name))
                    .find(|text| !text.is_empty())
                    .unwrap_or("Code Security Finding")
                    .to_string();
                let geo = azure_region_coords("global");
                let cat = classify_threat_category(&title, "code_security", &title);
                let (tier, agent, action_ko, action_en) =
                    infer_tier_and_agent(&sev, "security");
                *cat_counts.entry(cat).or_insert(0) += 1;
                *vector_counts.entry(title.clone()).or_insert(0) += 1;
                *source_counts
                    .entry(format!("code-security:{repo_name}"))
                    .or_insert(0) += 1;
                events.push(json!({
                    "id": iid,
                    "detected_at": updated_at,
                    "source_table": "code_security",
                    "telemetry_kind": "exposure_surface",
                    "category": cat,
                    "severity": sev,
                    "state": "open",
                    "rule_id": title,
                    "vector": title,
                    "observation": format!("Repository {repo_name}: {title}"),
                    "mitre": infer_mitre_technique(&title, cat),
                    "tier": tier,
                    "agent": agent,
                    "action_ko": action_ko,
                    "action_en": action_en,
                    "origin_ip": Value::Null,
                    "origin_code": Value::Null,
                    "origin_country": Value::Null,
                    "origin_lon": Value::Null,
                    "origin_lat": Value::Null,
                    "hub_code": geo.code,
                    "hub_name": geo.display_name,
                    "region": "global",
                    "dst_lon": geo.lon,
                    "dst_lat": geo.lat,
                    "subscription": repo_name,
                    "resource": repo_name,
                    "resource_ref": format!("runtime:code-security-issues:{repo_name}:{}", cell_or_empty(issue, "commit_sha")),
                    "synthetic": false
                }));
            }
        }
    }

    if cs_issue_count > 0 {
        surface_counts.insert(String::from("code_security"), cs_issue_count);
    }

    // Read persisted coverage snapshot (from air-gapped ingest or collector)
    let mut persisted_cov_map: BTreeMap<String, String> = BTreeMap::new();
    let mut coverage_updated_at = String::new();
    if let Ok(cov) = cov_res {
        if let Some(row) = cov.rows.first() {
            let parsed = parse_json_cell(row, 0);
            coverage_updated_at = cell_str(row, 1);
            if let Some(surfaces_obj) = parsed.get("surfaces").and_then(Value::as_object) {
                for (k, v) in surfaces_obj {
                    if let Some(st) = v.as_str() {
                        persisted_cov_map.insert(k.clone(), st.to_string());
                    }
                }
            }
        }
    }

    // Real T0 / T1 / T2 defense counts from audit_log (distinguishing Shadow evaluation vs Enforced blocks)
    let mut audit_t0: i64 = 0;
    let mut audit_t0_shadow: i64 = 0;
    let mut audit_t0_enforced: i64 = 0;
    let mut audit_t1: i64 = 0;
    let mut audit_t2: i64 = 0;
    if let Ok(ac) = audit_cnt_res {
        for row in &ac.rows {
            let kind = cell_str(row, 0);
            let mode = cell_str(row, 1).to_ascii_lowercase();
            let cnt = cell_i64(row, 2).unwrap_or(0);
            match kind.as_str() {
                "control_loop.t0_evaluate" | "control_loop.compliant" => {
                    audit_t0 += cnt;
                    if mode == "enforce" || mode == "enforced" || mode == "autonomous" {
                        audit_t0_enforced += cnt;
                    } else {
                        audit_t0_shadow += cnt;
                    }
                }
                "control_loop.t1_evaluate" | "rca.hypothesis" => audit_t1 += cnt,
                "hil.requested" | "risk_gate.unified" | "hil.request.dispatch_unavailable" => {
                    audit_t2 += cnt
                }
                _ => {}
            }
        }
    }

    // Recent audit records for evidence disclosure
    let mut audit_history: Vec<Value> = Vec::new();
    if let Ok(ar) = audit_rec_res {
        for row in &ar.rows {
            let event_id = cell_str(row, 0);
            let actor = cell_str(row, 1);
            let action_kind = cell_str(row, 2);
            let mode = cell_str(row, 3);
            let entry = parse_json_cell(row, 4);
            let created_at = cell_str(row, 5);
            let target = entry
                .get("resource_name")
                .or_else(|| entry.get("target"))
                .or_else(|| entry.get("rule_id"))
                .and_then(Value::as_str)
                .unwrap_or(&action_kind)
                .to_string();
            let tier = if action_kind.starts_with("hil.") || action_kind == "risk_gate.unified" {
                "T2"
            } else if action_kind.contains("t1") || action_kind == "rca.hypothesis" {
                "T1"
            } else {
                "T0"
            };
            audit_history.push(json!({
                "id": event_id,
                "created_at": created_at,
                "actor": actor,
                "action_kind": action_kind,
                "mode": mode,
                "target": target,
                "tier": tier,
            }));
        }
    }

    let mut observed_hubs: Vec<Value> = hub_map
        .into_values()
        .map(|h| {
            json!({
                "code": h.code,
                "region": h.region_key,
                "name": h.name,
                "provider": if h.provider.is_empty() { "Global" } else { h.provider },
                "country_code": if h.country_code.is_empty() { "GLB" } else { h.country_code },
                "lon": h.lon,
                "lat": h.lat,
                "resource_count": h.resource_count,
                "finding_count": h.finding_count,
                "high_risk_count": h.high_risk_count,
                "subscriptions": distinct_subscriptions(h.subscriptions),
                "resources": h.sample_resources,
            })
        })
        .collect();
    observed_hubs.sort_by(|a, b| {
        let fb = b["finding_count"].as_i64().unwrap_or(0);
        let fa = a["finding_count"].as_i64().unwrap_or(0);
        fb.cmp(&fa).then_with(|| {
            b["resource_count"]
                .as_i64()
                .unwrap_or(0)
                .cmp(&a["resource_count"].as_i64().unwrap_or(0))
        })
    });

    fn top_n(map: &BTreeMap<String, i64>, n: usize) -> Vec<Value> {
        let mut pairs: Vec<(&String, &i64)> = map.iter().collect();
        pairs.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        pairs
            .into_iter()
            .take(n)
            .map(|(k, v)| json!({ "label": k, "count": v }))
            .collect()
    }

    let total_tier_audit = audit_t0 + audit_t1 + audit_t2;
    let effective_t0 = if total_tier_audit > 0 {
        audit_t0
    } else {
        finding_tier_counts.0
    };
    let effective_t1 = if total_tier_audit > 0 {
        audit_t1
    } else {
        finding_tier_counts.1
    };
    let effective_t2 = if total_tier_audit > 0 {
        audit_t2
    } else {
        finding_tier_counts.2
    };
    let tier_mode = if audit_t0_enforced > 0 {
        "enforced"
    } else if total_tier_audit > 0 {
        "shadow_evaluation"
    } else {
        "posture_only"
    };

    let live_trajectories_count = events
        .iter()
        .filter(|e| e["telemetry_kind"].as_str() == Some("live_trajectory"))
        .count();
    let counts = DetectionCounts::of(&events);
    let total_detections = counts.total + uncounted_events;

    let catalog_summary =
        fdai_domain_core::subscription_security_shield::threat_catalog_summary_json();
    let rule_cnt = |surf_key: &str| -> u64 {
        catalog_summary
            .pointer(&format!("/by_surface/{surf_key}"))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let ddos_r = rule_cnt("ddos_volumetric");
    let waf_r = rule_cnt("l7_waf_http");
    let iam_r = rule_cnt("entra_identity");
    let edr_r = rule_cnt("defender_xdr");
    let k8s_r = rule_cnt("k8s_supply_chain");
    let ai_r = rule_cnt("ai_llm_mcp");

    let surface_specs: [(&str, &str, &str, String, String); 8] = [
        (
            "posture_ontology",
            "클라우드 노출 · 온톨로지",
            "Cloud Exposure & Ontology",
            String::from("로컬 PostgreSQL ontology_finding / ontology_resource 실시간 조회"),
            String::from("Live PostgreSQL ontology_finding & ontology_resource posture scan"),
        ),
        (
            "code_security",
            "코드 보안 · SCA/SAST",
            "Code Security (SAST/SCA)",
            String::from("로컬 state_kv 코드 보안 스캔 결과 연동"),
            String::from("Local state_kv code-security scan findings"),
        ),
        (
            "ddos_volumetric",
            "DDoS · 네트워크/OT",
            "DDoS, Network & OT",
            format!("폐쇄망 Pure-Rust L3/L4/L7 DDoS · MAD/Z-Score 200-OK 폭주 · MITM · ICS/OT 감지기 ({ddos_r}개 권위 규칙)"),
            format!("Air-gapped Pure-Rust L3/L4/L7 DDoS, MAD/Z-Score 200-OK flood, MITM & ICS/OT detector ({ddos_r} rules)"),
        ),
        (
            "l7_waf_http",
            "L7 WAF · API · CISA KEV",
            "L7 WAF, API & CISA KEV",
            format!("OWASP Top 10/CRS 4.x · OWASP API Top 10 · CISA KEV 엣지/서버/DB 시그니처 분석기 ({waf_r}개 권위 규칙)"),
            format!("OWASP Top 10/CRS 4.x, OWASP API Top 10 & CISA KEV edge/server/DB detector ({waf_r} rules)"),
        ),
        (
            "entra_identity",
            "클라우드 IAM · SaaS",
            "Cloud IAM & SaaS",
            format!("MITRE ATT&CK v18 Cloud/SaaS (Azure/AWS/GCP/Entra/Okta/GitHub/Snowflake) 감지기 ({iam_r}개 권위 규칙)"),
            format!("MITRE ATT&CK v18 Cloud/SaaS (Azure/AWS/GCP/Entra/Okta/GitHub/Snowflake) detector ({iam_r} rules)"),
        ),
        (
            "defender_xdr",
            "엔드포인트 · ADCS/EDR",
            "Endpoint, ADCS & EDR/XDR",
            format!("MITRE ATT&CK Enterprise · Sigma 랜섬웨어 · ADCS ESC1-8 · C2 · RMM · Linux/macOS 분석기 ({edr_r}개 권위 규칙)"),
            format!("MITRE ATT&CK Enterprise & Sigma ransomware, ADCS ESC1-8, C2, RMM & OS detector ({edr_r} rules)"),
        ),
        (
            "k8s_supply_chain",
            "Kubernetes · 공급망/CI-CD",
            "Kubernetes & Supply Chain",
            format!("Microsoft K8s 위협 매트릭스 · runc/Ingress-Nginx CVE · RBAC · etcd · CI/CD 공급망 감지기 ({k8s_r}개 권위 규칙)"),
            format!("Microsoft K8s Threat Matrix, runc/Ingress-Nginx CVEs, RBAC, etcd & CI/CD detector ({k8s_r} rules)"),
        ),
        (
            "ai_llm_mcp",
            "AI/LLM · MCP/A2A 가드",
            "AI / LLM, MCP & A2A Guard",
            format!("OWASP LLM Top 10 (2025) · MITRE ATLAS 프롬프트/메모리 오염 · MCP/A2A 감지기 ({ai_r}개 권위 규칙)"),
            format!("OWASP LLM Top 10 (2025) & MITRE ATLAS prompt/memory/MCP/A2A guard ({ai_r} rules)"),
        ),
    ];

    let mut observed_surface_count: usize = 0;
    let surface_coverage: Vec<Value> = surface_specs
        .iter()
        .map(|(id, label_ko, label_en, detail_ko, detail_en)| {
            let explicit_st = persisted_cov_map.get(*id).map(String::as_str);
            let is_observed = observed_surfaces.contains(*id) || explicit_st == Some("observed");
            if is_observed {
                observed_surface_count += 1;
            }
            let status = if is_observed {
                "observed"
            } else {
                explicit_st.unwrap_or("blind_spot")
            };
            let count = *surface_counts.get(*id).unwrap_or(&0);
            json!({
                "id": id,
                "label_ko": label_ko,
                "label_en": label_en,
                "status": status,
                "signal_count": count,
                "detail_ko": detail_ko,
                "detail_en": detail_en,
                "ingest_endpoint": "/api/v1/operations/threat-map/ingest",
            })
        })
        .collect();

    let mut origin_map: BTreeMap<String, (String, f64, f64, i64)> = BTreeMap::new();
    for ev in &events {
        if ev["telemetry_kind"].as_str() != Some("live_trajectory") {
            continue;
        }
        let (Some(lon), Some(lat)) = (ev["origin_lon"].as_f64(), ev["origin_lat"].as_f64()) else {
            continue;
        };
        let code = ev["origin_code"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("EXT")
            .to_string();
        let country = ev["origin_country"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(&code)
            .to_string();
        let ent = origin_map
            .entry(code)
            .or_insert_with(|| (country, lon, lat, 0));
        ent.3 += 1;
    }
    let mut observed_origins: Vec<Value> = origin_map
        .into_iter()
        .map(|(code, (country, lon, lat, count))| {
            json!({
                "code": code,
                "country": country,
                "lon": lon,
                "lat": lat,
                "count": count
            })
        })
        .collect();
    observed_origins.sort_by(|a, b| {
        b["count"]
            .as_i64()
            .unwrap_or(0)
            .cmp(&a["count"].as_i64().unwrap_or(0))
    });

    json!({
        "measurement_status": "measured",
        "source": "postgres-direct",
        "execution_authority": false,
        "zero_fabrication": true,
        "air_gapped_ready": true,
        "external_dependencies": 0,
        "geoip_engine": {
            "mode": "offline_pure_rust_rir_table",
            "external_calls": 0,
            "custom_csv_loaded": offline_geoip_custom_csv_loaded(),
            "env_var": "FDAI_OFFLINE_GEOIP_PATH",
            "supported_providers": ["Azure", "AWS", "GCP", "OCI", "Alibaba", "Tencent", "Huawei", "Yandex", "Korea CSP", "On-Prem", "Global ISO Countries"]
        },
        "threat_signature_catalog": catalog_summary,
        "subscription_filter": subscription_filter.unwrap_or("all"),
        "subscriptions": distinct_subscriptions(all_subscriptions),
        "summary": {
            "total_detections": total_detections,
            "resolved_count": counts.resolved,
            "live_trajectories": live_trajectories_count,
            "exposure_surface": total_detections - live_trajectories_count as i64,
            "high_risk_count": counts.high_risk,
            "critical_count": counts.critical,
            "high_risk_resolved_count": counts.high_risk_resolved,
            "hil_pending_count": hil_pending_count,
            "observed_hub_count": observed_hubs.len(),
            "observed_origin_count": observed_origins.len(),
            "observed_surfaces": observed_surface_count,
            "total_surfaces": surface_specs.len(),
            "tier_counts": {
                "T0": effective_t0,
                "T1": effective_t1,
                "T2": effective_t2
            },
            "tier_mode": tier_mode,
            "tier_breakdown": {
                "t0_shadow": audit_t0_shadow,
                "t0_enforced": audit_t0_enforced,
                "t1_review": effective_t1,
                "t2_hil": effective_t2
            },
            "tier_source": if total_tier_audit > 0 { "audit_log" } else { "ontology_finding" },
            "category_counts": cat_counts
        },
        "surface_coverage": surface_coverage,
        "coverage_updated_at": coverage_updated_at,
        "observed_hubs": observed_hubs,
        "observed_origins": observed_origins,
        "events": listed_events(events),
        "rankings": {
            "origins": top_n(&source_counts, 5),
            "targets": top_n(&target_counts, 5),
            "vectors": top_n(&vector_counts, 5)
        },
        "audit_history": audit_history
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_matches_bridges_uuid_and_neutralized_scope_hash() {
        let sub_uuid = "00000000-0000-0000-0000-00000000a060";
        let scope_hash = scope_prefix_for_subscription_id(sub_uuid);
        assert_eq!(scope_hash, "scope-bb38ee5b85434669");
        assert!(subscription_matches(&scope_hash, Some(sub_uuid)));
        assert!(subscription_matches(sub_uuid, Some(&scope_hash)));
        assert!(!subscription_matches("scope-49c6c38785e230d1", Some(sub_uuid)));
        assert!(is_real_subscription_scope_token(sub_uuid));
        assert!(is_real_subscription_scope_token(&scope_hash));
        assert!(!is_real_subscription_scope_token("change:arg:39260:17:096b1aa4d5f9"));
        assert!(!is_real_subscription_scope_token("network.nsg"));
        assert!(!is_real_subscription_scope_token("unknown"));
        assert!(!is_real_subscription_scope_token(&scope_prefix_for_subscription_id("unknown")));
    }

    #[test]
    fn one_subscription_is_listed_once() {
        let sub_uuid = "11111111-2222-3333-4444-555555555555";
        let listed = distinct_subscriptions(BTreeSet::from([
            sub_uuid.to_string(),
            scope_prefix_for_subscription_id(sub_uuid),
            "scope-0123456789abcdef".to_string(),
        ]));
        assert_eq!(listed, [sub_uuid, "scope-0123456789abcdef"]);
    }

    #[test]
    fn azure_region_coords_maps_real_azure_regions_precisely() {
        let wus3 = azure_region_coords("westus3");
        assert_eq!(wus3.code, "WUS3");
        assert_eq!(wus3.provider, "Azure");
        assert!((wus3.lon - (-112.07)).abs() < 0.1);

        let krc = azure_region_coords("Korea Central");
        assert_eq!(krc.code, "KRC");
        assert!((krc.lat - 37.57).abs() < 0.1);

        let aws = resolve_geo_location("ap-northeast-2");
        assert_eq!(aws.provider, "AWS");
        assert_eq!(aws.country_code, "KR");

        let gcp = resolve_geo_location("asia-northeast3");
        assert_eq!(gcp.provider, "GCP");
        assert_eq!(gcp.country_code, "KR");

        let cn = resolve_geo_location("중국");
        assert_eq!(cn.country_code, "CN");
        assert!((cn.lon - 116.40).abs() < 0.2);

        let ru = resolve_geo_location("러시아");
        assert_eq!(ru.country_code, "RU");
        assert!((ru.lon - 37.62).abs() < 0.2);

        let yandex = resolve_geo_location("ru-central1");
        assert_eq!(yandex.country_code, "RU");

        let unknown = azure_region_coords("unknown-region-xyz");
        assert_eq!(unknown.code, "GLB");
    }

    #[test]
    fn threat_category_classifier_avoids_ddos_misclassification_and_detects_real_ddos() {
        assert_eq!(
            classify_threat_category(
                "object-storage.private-endpoint.required",
                "security",
                "public access"
            ),
            "exploit"
        );
        assert_eq!(
            classify_threat_category(
                "secret-store.purge-protection.enabled",
                "security",
                "keyvault"
            ),
            "phishing"
        );
        // Must NEVER misclassify missing diagnostic settings or HA drift as DDoS
        assert_ne!(
            classify_threat_category(
                "secret-store.diagnostic-settings-required",
                "security",
                "telemetry"
            ),
            "ddos"
        );
        assert_ne!(
            classify_threat_category("postgresql-server.high-availability", "reliability", "zone"),
            "ddos"
        );
        // Real L3/L4 and L7 DDoS signals must classify cleanly as "ddos"
        assert_eq!(
            classify_threat_category(
                "ddos.syn-flood.mitigation",
                "security",
                "syn-flood volumetric"
            ),
            "ddos"
        );
        assert_eq!(
            classify_threat_category("l7.http-flood.spike", "security", "volumetric flood"),
            "ddos"
        );
        assert_eq!(
            classify_threat_category("container.cryptominer.detected", "security", "ransomware"),
            "malware"
        );
        // Must NEVER misclassify TLS/cryptographic policy or VM/container image governance as malware:
        assert_ne!(
            classify_threat_category("tls.weak-crypto.cipher", "security", "cryptography policy"),
            "malware"
        );
        assert_ne!(
            classify_threat_category("container.image-pinning.required", "security", "base image digest"),
            "malware"
        );
        assert_eq!(
            classify_threat_category("container.malicious-image.detected", "security", "trojan-image"),
            "malware"
        );
    }

    #[test]
    fn offline_geoip_wrapper_resolves_public_and_internal_ips_without_network() {
        let pub_kr = resolve_offline_geo("211.36.133.10");
        assert_eq!(pub_kr.country_code.as_deref(), Some("KR"));
        assert!(pub_kr.lon.is_some() && pub_kr.lat.is_some());

        let internal = resolve_offline_geo("10.240.0.15");
        assert_eq!(internal.country_code.as_deref(), Some("VNET"));
        assert_eq!(internal.lon, None);
    }

    #[tokio::test]
    async fn unconfigured_db_returns_honest_not_measured_envelope() {
        let db = DbHandle::from_dsn_opt(None, false);
        let val = fetch_threat_map(&db, None).await;
        assert_eq!(val["measurement_status"], "not-measured");
        assert_eq!(val["reason"], "database_not_configured");
    }

    #[test]
    fn a_shortened_list_keeps_its_complete_counts() {
        let event = |source: &str, severity: &str, state: &str| {
            json!({"source_table": source, "severity": severity, "state": state})
        };
        let mut events = vec![event("ontology_finding", "critical", "open")];
        events.extend((0..99).map(|_| event("ontology_finding", "medium", "open")));
        events.extend((0..120).map(|_| event("state_kv", "high", "resolved")));
        events.extend((0..41).map(|_| event("code_security", "high", "open")));
        assert_eq!(
            DetectionCounts::of(&events),
            DetectionCounts {
                total: 261,
                resolved: 120,
                high_risk: 162,
                critical: 1,
                high_risk_resolved: 120
            }
        );
        let listed = listed_events(events);
        assert_eq!(listed.len(), LISTED_FINDINGS + LISTED_LIVE_EVENTS + LISTED_CODE_ISSUES);
        assert_eq!(listed[0]["severity"], "critical");
    }

    #[tokio::test]
    #[ignore = "needs PostgreSQL: set FDAI_VALIDATION_DATABASE_URL"]
    async fn every_security_finding_of_the_selected_subscription_counts() {
        let mine = "11111111-2222-3333-4444-555555555555";
        let other = "99999999-2222-3333-4444-555555555555";
        let (my_scope, other_scope) =
            (scope_prefix_for_subscription_id(mine), scope_prefix_for_subscription_id(other));
        let graph = crate::repos::test_graph::TestGraph::create("threat_map", &[], &[]).await;
        // The other subscription has enough worse findings and newer events to fill every list.
        graph
            .run(&format!(
                "ALTER TABLE ontology_finding ADD COLUMN details jsonb; \
                 CREATE TABLE state_kv (key text PRIMARY KEY, value jsonb, updated_at timestamptz DEFAULT now()); \
                 CREATE TABLE code_security_scan_run (run_id text, repo_id text, commit_sha text, git_ref text, \
                   trigger_kind text, status text, prepared_digest text, coverage_complete bool, coverage_receipt jsonb, \
                   diff_summary jsonb, issues_count int, sbom_count int, secrets_count int, issues_json jsonb, \
                   duration_ms bigint, actor_oid text, started_at timestamptz); \
                 CREATE TABLE audit_log (seq bigserial, event_id text, correlation_id text, actor text, \
                   action_kind text, mode text, entry jsonb, created_at timestamptz DEFAULT now()); \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) \
                   SELECT 'r' || i, '{other_scope}/vm/' || i, 'critical', 'open', now(), '{{\"category\": \"security\"}}'::jsonb \
                     FROM generate_series(1, 200) i \
                   UNION ALL SELECT 'secret-store.r' || i, '{my_scope}/kv/' || i, 'medium', 'open', now(), '{{}}' \
                     FROM generate_series(1, 90) i; \
                 INSERT INTO ontology_finding (rule_id, resource_ref, severity, state, detected_at, details) VALUES \
                   ('defender.assessment.a', '{my_scope}/vm/d', 'high', 'open', now(), '{{\"source_provider\": \"defender_for_cloud\"}}'), \
                   ('azure_policy.x', '/subscriptions/{mine}/resourceGroups/rg/p', 'medium', 'open', now(), '{{\"source_provider\": \"azure_policy\"}}'), \
                   ('code_security.attack_path', '{my_scope}/vm/c', 'critical', 'open', now(), '{{}}'), \
                   ('cache.zone-redundant', '{my_scope}/cache/1', 'high', 'open', now(), '{{\"category\": \"reliability\"}}'), \
                   ('secret-store.old', '{my_scope}/kv/9', 'high', 'resolved', now(), '{{}}'); \
                 INSERT INTO state_kv SELECT 'runtime:threat-event:o' || i, \
                     jsonb_build_object('subscription', '{other}', 'severity', 'high'), now() FROM generate_series(1, 150) i; \
                 INSERT INTO state_kv VALUES ('runtime:threat-event:m', \
                     jsonb_build_object('subscription', '{my_scope}', 'severity', 'high'), now() - interval '1 day'); \
                 INSERT INTO state_kv SELECT 'runtime:code-security-issues:repo' || i || ':abc', \
                     jsonb_build_object('issues', jsonb_build_array( \
                       jsonb_build_object('issue_id', 'shared', 'severity', 'high', 'title', 'Weak cipher'), \
                       jsonb_build_object('issue_id', 'own' || i, 'severity', 'critical', 'title', 'Injection'), \
                       jsonb_build_object('issue_id', 'low' || i, 'severity', 'low'))) FROM generate_series(1, 9) i"
            ))
            .await;
        let one = fetch_threat_map(&graph.db, Some(mine)).await;
        let all = fetch_threat_map(&graph.db, None).await;
        graph.remove().await;

        assert_eq!(one["measurement_status"], "measured", "{one}");
        // 90 key vault findings, Defender for Cloud, Azure Policy, the attack path and one live event.
        assert_eq!(one["summary"]["total_detections"], 94);
        assert_eq!(one["summary"]["high_risk_count"], 3);
        assert_eq!(one["summary"]["critical_count"], 1);
        let events = one["events"].as_array().expect("events");
        assert_eq!(events.len(), LISTED_FINDINGS + 1);
        for rule in ["defender.assessment.a", "code_security.attack_path"] {
            assert!(events.iter().any(|e| e["rule_id"] == rule), "{rule}");
        }
        // The code issues of nine repositories, one of which they share. They name no subscription.
        assert_eq!(all["summary"]["total_detections"], 94 + 200 + 150 + 10);
        assert!(!events.iter().any(|e| e["source_table"] == "code_security"));
    }
}
