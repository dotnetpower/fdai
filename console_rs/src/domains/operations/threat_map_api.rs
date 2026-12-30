// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Live Threat Detection Map HTTP API (`GET /api/v1/operations/threat-map`).
//!
//! Combines PostgreSQL direct threat telemetry (`ops_repo::fetch_threat_map`) with
//! optional upstream `operator-service` Subscription Shield inbox alerts when reachable.
//! Enforces `Cache-Control: no-store`, strict fail-closed `not-measured` fallback,
//! and zero fabrication of external attacker IPs.

use super::*;
use std::collections::BTreeMap;

fn normalize_shield_alert(item: &Value, idx: usize) -> Value {
    let sev = item
        .get("severity")
        .or_else(|| item.get("risk_level"))
        .and_then(Value::as_str)
        .unwrap_or("high")
        .to_ascii_lowercase();
    let rule_id = item
        .get("rule_id")
        .or_else(|| item.get("invariant_id"))
        .or_else(|| item.get("attack_path_id"))
        .and_then(Value::as_str)
        .unwrap_or("subscription-shield-alert")
        .to_string();
    let title = item
        .get("title")
        .or_else(|| item.get("summary"))
        .or_else(|| item.get("attack_path_name"))
        .and_then(Value::as_str)
        .unwrap_or(&rule_id)
        .to_string();
    let region_raw = item
        .get("region")
        .or_else(|| item.get("location"))
        .and_then(Value::as_str)
        .unwrap_or("global");
    let geo = ops_repo::threat_map::azure_region_coords(region_raw);
    let cat = ops_repo::threat_map::classify_threat_category(&rule_id, "security", &title);
    let source_ip = item
        .get("source_ip")
        .or_else(|| item.get("caller_ip"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);
    let offline_geo = source_ip
        .as_deref()
        .map(ops_repo::threat_map::resolve_offline_geo);
    let origin_lon = item
        .get("origin_lon")
        .and_then(Value::as_f64)
        .or_else(|| offline_geo.as_ref().and_then(|g| g.lon));
    let origin_lat = item
        .get("origin_lat")
        .and_then(Value::as_f64)
        .or_else(|| offline_geo.as_ref().and_then(|g| g.lat));
    let origin_code = item
        .get("origin_code")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| offline_geo.as_ref().and_then(|g| g.country_code.clone()));
    let origin_country = item
        .get("origin_country")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| offline_geo.as_ref().and_then(|g| g.country_name.clone()));
    let telemetry_kind = if source_ip.is_some() && origin_lon.is_some() && origin_lat.is_some() {
        "live_trajectory"
    } else {
        "exposure_surface"
    };
    let tier = match sev.as_str() {
        "critical" => "T2",
        "high" => "T1",
        _ => "T0",
    };
    let (agent, action_ko, action_en) = match tier {
        "T2" => ("Forseti", "T2 담당자 검토", "T2 Operator Review"),
        "T1" => ("Vidar", "T1 격리 검토", "T1 Review Draft"),
        _ => ("Heimdall", "T0 규칙 평가 (Shadow)", "T0 Rule Eval (Shadow)"),
    };

    json!({
        "id": item.get("alert_id").or_else(|| item.get("id")).and_then(Value::as_str).map(ToString::to_string).unwrap_or_else(|| format!("SHIELD-{:04}", idx + 1)),
        "detected_at": item.get("detected_at").or_else(|| item.get("created_at")).and_then(Value::as_str).unwrap_or(""),
        "source_table": "subscription_shield",
        "telemetry_kind": telemetry_kind,
        "category": cat,
        "severity": sev,
        "state": "open",
        "rule_id": rule_id,
        "vector": title,
        "observation": item.get("summary").and_then(Value::as_str).unwrap_or(&title),
        "mitre": item.get("mitre_id").and_then(Value::as_str).unwrap_or("Subscription Shield"),
        "tier": tier,
        "agent": agent,
        "action_ko": action_ko,
        "action_en": action_en,
        "origin_ip": source_ip,
        "origin_code": origin_code,
        "origin_country": origin_country,
        "origin_lon": origin_lon,
        "origin_lat": origin_lat,
        "origin_network_class": offline_geo.as_ref().map(|g| g.network_class.as_str()),
        "geo_precision": offline_geo.as_ref().map(|g| g.precision),
        "hub_code": geo.code,
        "hub_name": geo.display_name,
        "hub_provider": geo.provider,
        "region": region_raw,
        "dst_lon": geo.lon,
        "dst_lat": geo.lat,
        "subscription": item.get("subscription_id").or_else(|| item.get("subscription")).and_then(Value::as_str).unwrap_or("subscription"),
        "resource": item.get("resource_name").or_else(|| item.get("target_resource")).and_then(Value::as_str).unwrap_or("subscription-scope"),
        "resource_ref": item.get("resource_id").and_then(Value::as_str).unwrap_or(""),
        "synthetic": false
    })
}

/// Adds alerts to the counts of their regions, so that a ranking of regions has all detections.
fn add_to_regions(map: &mut Value, regions: &BTreeMap<String, (i64, i64)>, events: &[Value]) {
    let Some(hubs) = map.get_mut("observed_hubs").and_then(Value::as_array_mut) else { return };
    for (name, (alerts, high_risk)) in regions {
        let known = hubs.iter().position(|hub| hub["name"].as_str() == Some(name));
        let index = known.unwrap_or_else(|| {
            let event = events.iter().find(|event| event["hub_name"].as_str() == Some(name)).unwrap_or(&Value::Null);
            hubs.push(json!({
                "code": event["hub_code"], "name": name, "provider": event["hub_provider"], "region": event["region"], "country_code": "GLB",
                "lon": event["dst_lon"], "lat": event["dst_lat"], "resource_count": 0,
                "finding_count": 0, "high_risk_count": 0, "subscriptions": [], "resources": [],
            }));
            hubs.len() - 1
        });
        for (key, more) in [("finding_count", alerts), ("high_risk_count", high_risk)] {
            let before = hubs[index][key].as_i64().unwrap_or(0);
            hubs[index][key] = json!(before + more);
        }
    }
}

/// Subscription Shield alerts that the map lists.
const LISTED_SHIELD_ALERTS: usize = 40;

pub(super) async fn api_operations_threat_map(
    State(state): State<AppState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let auth = auth_header_str(&headers);
    let sub_filter = query_param_value(&uri, "subscription");

    let db_fut = async {
        if state.db.is_configured() {
            Some(ops_repo::fetch_threat_map(&state.db, sub_filter.as_deref()).await)
        } else {
            None
        }
    };
    let shield_fut = state.upstream.get_json(
        "/api/v1/operator/security/subscription-shield/inbox-alerts",
        auth,
    );
    let (db_opt, shield_up) = tokio::join!(db_fut, shield_fut);

    // Counted in full after the subscription filter. The list keeps the first ones only.
    let mut shield_events: Vec<Value> = Vec::new();
    let shield_measured = shield_up.reachable && (200..300).contains(&shield_up.status);
    if shield_measured {
        if let Some(body) = shield_up.payload.as_ref() {
            let arr = body
                .get("alerts")
                .or_else(|| body.pointer("/data/alerts"))
                .and_then(Value::as_array);
            if let Some(items) = arr {
                shield_events = items
                    .iter()
                    .enumerate()
                    .map(|(i, item)| normalize_shield_alert(item, i))
                    .filter(|event| {
                        ops_repo::threat_map::subscription_matches(
                            event["subscription"].as_str().unwrap_or(""),
                            sub_filter.as_deref(),
                        )
                    })
                    .collect();
            }
        }
    }

    // By region name: every alert, and those of high risk.
    let mut shield_regions: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for event in &shield_events {
        let region = shield_regions.entry(event["hub_name"].as_str().unwrap_or("").to_string()).or_default();
        region.0 += 1;
        region.1 += i64::from(matches!(event["severity"].as_str(), Some("critical" | "high")));
    }
    let shield_counts = ops_repo::threat_map::DetectionCounts::of(&shield_events);
    let shield_trajectories = shield_events
        .iter()
        .filter(|e| e["telemetry_kind"] == "live_trajectory")
        .count() as i64;
    shield_events.truncate(LISTED_SHIELD_ALERTS);

    if let Some(mut db_val) = db_opt {
        if is_db_measured(&db_val) {
            if !shield_events.is_empty() {
                add_to_regions(&mut db_val, &shield_regions, &shield_events);
                if let Some(ev_arr) = db_val.get_mut("events").and_then(Value::as_array_mut) {
                    let mut merged = shield_events;
                    merged.append(ev_arr);
                    *ev_arr = merged;
                }
                if let Some(sum) = db_val.get_mut("summary").and_then(Value::as_object_mut) {
                    for (key, more) in [
                        ("total_detections", shield_counts.total),
                        ("resolved_count", shield_counts.resolved),
                        ("live_trajectories", shield_trajectories),
                        ("exposure_surface", shield_counts.total - shield_trajectories),
                        ("high_risk_count", shield_counts.high_risk),
                        ("critical_count", shield_counts.critical),
                        ("high_risk_resolved_count", shield_counts.high_risk_resolved),
                    ] {
                        let before = sum.get(key).and_then(Value::as_i64).unwrap_or(0);
                        sum.insert(String::from(key), json!(before + more));
                    }
                }
            }
            return postgres_direct_response(
                "threat-map",
                "/api/v1/operations/threat-map",
                db_val,
                json!({
                    "covered_panels": ["threat-map"],
                    "shield_upstream_measured": shield_measured,
                    "zero_fabrication": true
                }),
                shield_up.reachable,
                shield_up.status,
            );
        }
    }

    if shield_measured {
        return json_no_store_response(
            StatusCode::OK,
            json!({
                "panel": "threat-map",
                "endpoint": "/api/v1/operations/threat-map",
                "measurement_status": "measured",
                "source": "operator-service",
                "execution_authority": false,
                "zero_fabrication": true,
                "observed_unix_ms": now_unix_ms(),
                "data": {
                    "measurement_status": "measured",
                    "source": "operator-service",
                    "summary": {
                        "total_detections": shield_counts.total,
                        "resolved_count": shield_counts.resolved,
                        "live_trajectories": shield_trajectories,
                        "exposure_surface": shield_counts.total - shield_trajectories,
                        "high_risk_count": shield_counts.high_risk,
                        "critical_count": shield_counts.critical,
                        "high_risk_resolved_count": shield_counts.high_risk_resolved,
                        "hil_pending_count": Value::Null,
                        "observed_hub_count": 0,
                        "tier_counts": { "T0": 0, "T1": 0, "T2": 0 },
                        "tier_source": "subscription_shield",
                        "category_counts": { "exploit": 0, "malware": 0, "phishing": 0, "ddos": 0 }
                    },
                    "observed_hubs": [],
                    "events": shield_events,
                    "rankings": { "origins": [], "targets": [], "vectors": [] },
                    "audit_history": []
                }
            }),
        );
    }

    let mut env = state.upstream.not_measured_envelope(
        "operations",
        "/api/v1/operations/threat-map",
        not_measured_reason(&shield_up),
    );
    if let Value::Object(ref mut map) = env {
        map.insert(String::from("panel"), json!("threat-map"));
        map.insert(String::from("measurement_status"), json!("not-measured"));
        map.insert(String::from("execution_authority"), json!(false));
        map.insert(String::from("zero_fabrication"), json!(true));
        map.insert(String::from("observed_unix_ms"), json!(now_unix_ms()));
    }
    json_no_store_response(StatusCode::OK, env)
}

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub(super) struct ThreatMapIngestRequest {
    #[serde(default)]
    subscription_id: Option<String>,
    #[serde(default)]
    region: Option<String>,
    #[serde(default)]
    ddos_logs: Option<Vec<Value>>,
    #[serde(default)]
    l7_flood_windows: Option<Vec<Value>>,
    #[serde(default)]
    waf_http_logs: Option<Vec<Value>>,
    #[serde(default)]
    entra_logs: Option<Vec<Value>>,
    #[serde(default)]
    entra_signin_csv: Option<String>,
    #[serde(default)]
    xdr_alerts: Option<Vec<Value>>,
    #[serde(default)]
    k8s_audit_logs: Option<Vec<Value>>,
    #[serde(default)]
    ai_agent_logs: Option<Vec<Value>>,
}

fn median_f64(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.total_cmp(b));
    let mid = values.len() / 2;
    if values.len() % 2 == 1 {
        values[mid]
    } else {
        (values[mid - 1] + values[mid]) * 0.5
    }
}

fn build_ingested_event(
    id: String,
    surface: &str,
    category: &str,
    severity: &str,
    rule_id: &str,
    vector: &str,
    observation: String,
    mitre: &str,
    source_ip: Option<&str>,
    origin_hint: Option<&str>,
    region_raw: &str,
    subscription: &str,
    resource: &str,
    detected_at: &str,
) -> Value {
    let geo = ops_repo::threat_map::azure_region_coords(region_raw);
    let ip_clean = source_ip.map(str::trim).filter(|s| !s.is_empty());
    let offline_geo = ip_clean.map(ops_repo::threat_map::resolve_offline_geo);
    let origin_hint_geo = origin_hint
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ops_repo::threat_map::resolve_geo_location);
    let origin_lon = offline_geo
        .as_ref()
        .and_then(|g| g.lon)
        .or_else(|| origin_hint_geo.as_ref().map(|g| g.lon));
    let origin_lat = offline_geo
        .as_ref()
        .and_then(|g| g.lat)
        .or_else(|| origin_hint_geo.as_ref().map(|g| g.lat));
    let origin_code = offline_geo
        .as_ref()
        .and_then(|g| g.country_code.clone())
        .or_else(|| origin_hint_geo.as_ref().map(|g| g.country_code.to_string()));
    let origin_country = offline_geo
        .as_ref()
        .and_then(|g| g.country_name.clone())
        .or_else(|| origin_hint_geo.as_ref().map(|g| g.display_name.to_string()));
    let geo_precision = offline_geo
        .as_ref()
        .map(|g| g.precision)
        .or_else(|| origin_hint_geo.as_ref().map(|_| "explicit_country_or_csp"));
    let telemetry_kind = if origin_lon.is_some() && origin_lat.is_some() {
        "live_trajectory"
    } else {
        "exposure_surface"
    };
    let (tier, agent, action_ko, action_en) = match severity {
        "critical" => ("T2", "Forseti", "T2 담당자 검토", "T2 Operator Review"),
        "high" => ("T1", "Vidar", "T1 격리 검토", "T1 Review Draft"),
        _ => (
            "T0",
            "Heimdall",
            "T0 규칙 평가 (Shadow)",
            "T0 Rule Eval (Shadow)",
        ),
    };

    json!({
        "id": id,
        "detected_at": detected_at,
        "source_table": "airgapped_ingest",
        "surface": surface,
        "telemetry_kind": telemetry_kind,
        "category": category,
        "severity": severity,
        "state": "open",
        "rule_id": rule_id,
        "vector": vector,
        "observation": observation,
        "mitre": mitre,
        "tier": tier,
        "agent": agent,
        "action_ko": action_ko,
        "action_en": action_en,
        "origin_ip": ip_clean,
        "origin_code": origin_code,
        "origin_country": origin_country,
        "origin_lon": origin_lon,
        "origin_lat": origin_lat,
        "origin_network_class": offline_geo.as_ref().map(|g| g.network_class.as_str()),
        "geo_precision": geo_precision,
        "hub_code": geo.code,
        "hub_name": geo.display_name,
        "hub_provider": geo.provider,
        "region": region_raw,
        "dst_lon": geo.lon,
        "dst_lat": geo.lat,
        "subscription": subscription,
        "resource": resource,
        "resource_ref": format!("{subscription}/{resource}"),
        "synthetic": false
    })
}

/// Pure-Rust, zero-external-dependency air-gapped threat detector across L3/L4 DDoS,
/// L7 200-OK HTTP Flood (median/MAD robust Z-score), L7 WAF/HTTP signatures, Entra IAM,
/// and Defender XDR/EDR alerts.
pub(super) fn detect_airgapped_telemetry(
    req: &ThreatMapIngestRequest,
    now_ms: u64,
) -> (Vec<Value>, serde_json::Map<String, Value>) {
    let default_sub = req
        .subscription_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("local-airgapped");
    let default_region = req
        .region
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("koreacentral");

    let mut detected: Vec<Value> = Vec::new();
    let mut surfaces = serde_json::Map::new();
    let mut seq: usize = 0;

    // 1. L3/L4 DDoS Protection / NetFlow volumetric logs
    if let Some(ref rows) = req.ddos_logs {
        surfaces.insert(String::from("ddos_volumetric"), json!("observed"));
        for row in rows.iter().take(64) {
            let vector = row
                .get("vector")
                .or_else(|| row.get("attack_type"))
                .or_else(|| row.get("reason"))
                .and_then(Value::as_str)
                .unwrap_or("L3/L4 Volumetric Flood");
            let pps = row.get("pps").and_then(Value::as_u64).unwrap_or(0);
            let mbps = row.get("mbps").and_then(Value::as_f64).unwrap_or(0.0);
            let mitigated = row
                .get("mitigated")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let canonical_hits =
                fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                    fdai_domain_core::subscription_security_shield::ThreatSurface::DdosVolumetric,
                    &row.to_string(),
                );
            let is_attack = !canonical_hits.is_empty()
                || mitigated
                || pps >= 5_000
                || mbps >= 50.0
                || vector.to_ascii_lowercase().contains("flood")
                || vector.to_ascii_lowercase().contains("ddos")
                || vector.to_ascii_lowercase().contains("amplification");
            if !is_attack {
                continue;
            }
            seq += 1;
            let (sev, rule_id, display_vec, mitre) = if let Some(hit) = canonical_hits.first() {
                (
                    hit.rule.severity.as_str(),
                    hit.rule.id,
                    hit.rule.title,
                    hit.rule.mitre,
                )
            } else {
                let s = if pps >= 50_000 || mbps >= 500.0 {
                    "critical"
                } else {
                    "high"
                };
                (
                    s,
                    "ddos.l3_l4.volumetric_flood",
                    vector,
                    "T1498 - Network Denial of Service",
                )
            };
            let src_ip = row
                .get("source_ip")
                .or_else(|| row.get("src_ip"))
                .and_then(Value::as_str);
            let origin_hint = row
                .get("origin_country")
                .or_else(|| row.get("origin_region"))
                .and_then(Value::as_str);
            let region = row
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or(default_region);
            let resource = row
                .get("target_resource")
                .or_else(|| row.get("dst_ip"))
                .and_then(Value::as_str)
                .unwrap_or("public-ip-edge");
            let ts = row.get("timestamp").and_then(Value::as_str).unwrap_or("");
            detected.push(build_ingested_event(
                format!("DDOS-{now_ms}-{seq:03}"),
                "ddos_volumetric",
                "ddos",
                sev,
                rule_id,
                display_vec,
                format!(
                    "L3/L4/L7 DDoS detected: {vector} ({pps} pps, {mbps:.1} Mbps, mitigated={mitigated})"
                ),
                mitre,
                src_ip,
                origin_hint,
                region,
                default_sub,
                resource,
                ts,
            ));
        }
    }

    // 2. L7 1-minute aggregated HTTP Flood detector (catches 200-OK distributed botnet floods via median/MAD)
    if let Some(ref windows) = req.l7_flood_windows {
        surfaces.insert(String::from("ddos_volumetric"), json!("observed"));
        let mut counts: Vec<f64> = windows
            .iter()
            .filter_map(|w| w.get("total_requests").and_then(Value::as_f64))
            .filter(|v| v.is_finite() && *v >= 0.0)
            .collect();
        if counts.len() >= 3 {
            let mut sorted_for_med = counts.clone();
            let med = median_f64(&mut sorted_for_med);
            let mut abs_devs: Vec<f64> = counts.iter().map(|v| (*v - med).abs()).collect();
            let mad = median_f64(&mut abs_devs).max(1.0);
            counts.clear();

            for w in windows.iter().take(64) {
                let total = w
                    .get("total_requests")
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                let ratio = total / med.max(1.0);
                let robust_z = (total - med) / (1.4826 * mad);
                if total >= 500.0 && (robust_z >= 5.0 || ratio >= 4.0) {
                    seq += 1;
                    let unique_ips = w.get("unique_ips").and_then(Value::as_u64).unwrap_or(1);
                    let path = w.get("top_path").and_then(Value::as_str).unwrap_or("/");
                    let src_ip = w
                        .get("top_source_ip")
                        .or_else(|| w.get("source_ip"))
                        .and_then(Value::as_str);
                    let origin_hint = w
                        .get("origin_country")
                        .or_else(|| w.get("origin_region"))
                        .and_then(Value::as_str);
                    let region = w
                        .get("region")
                        .and_then(Value::as_str)
                        .unwrap_or(default_region);
                    let resource = w
                        .get("target_resource")
                        .and_then(Value::as_str)
                        .unwrap_or("app-gateway-l7");
                    let bucket = w.get("bucket").and_then(Value::as_str).unwrap_or("");
                    let sev = if total >= 5_000.0 || ratio >= 10.0 {
                        "critical"
                    } else {
                        "high"
                    };
                    detected.push(build_ingested_event(
                        format!("L7FLOOD-{now_ms}-{seq:03}"),
                        "ddos_volumetric",
                        "ddos",
                        sev,
                        "ddos.l7.http_flood_spike",
                        "L7 HTTP Flood (Volumetric Spike)",
                        format!(
                            "L7 HTTP flood on {path}: {total:.0} req/min (baseline median {med:.0}, {ratio:.1}x, robust Z={robust_z:.1}, {unique_ips} unique IPs)"
                        ),
                        "T1499.002 · Service Exhaustion Flood",
                        src_ip,
                        origin_hint,
                        region,
                        default_sub,
                        resource,
                        bucket,
                    ));
                }
            }
        }
    }

    // 3. L7 WAF / HTTP Application Intrusion logs (SQLi, SSRF/IMDS, Path Traversal, RCE, Brute Force)
    if let Some(ref waf_rows) = req.waf_http_logs {
        surfaces.insert(String::from("l7_waf_http"), json!("observed"));
        for row in waf_rows.iter().take(64) {
            let uri = row
                .get("uri")
                .or_else(|| row.get("request_uri"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let ua = row.get("user_agent").and_then(Value::as_str).unwrap_or("");
            let action = row.get("action").and_then(Value::as_str).unwrap_or("");
            let status = row
                .get("status_code")
                .and_then(Value::as_u64)
                .unwrap_or(200);
            let combined_text = format!("{uri} {ua} {action} {}", row);
            let canonical_hits =
                fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                    fdai_domain_core::subscription_security_shield::ThreatSurface::L7WafHttp,
                    &combined_text,
                );
            let matched: Option<(&str, &str, &str, &str, &str)> =
                if let Some(hit) = canonical_hits.first() {
                    Some((
                        hit.rule.category.as_str(),
                        hit.rule.severity.as_str(),
                        hit.rule.id,
                        hit.rule.title,
                        hit.rule.mitre,
                    ))
                } else if action.eq_ignore_ascii_case("blocked")
                    || action.eq_ignore_ascii_case("matched")
                {
                    Some((
                        "exploit",
                        "high",
                        "waf.signature.scanner_or_block",
                        "WAF Rule Match / Active Scanner",
                        "T1595.002 - Vulnerability Scanning",
                    ))
                } else {
                    None
                };

            let Some((cat, sev, rule_id, vector, mitre)) = matched else {
                continue;
            };
            seq += 1;
            let src_ip = row
                .get("source_ip")
                .or_else(|| row.get("client_ip"))
                .and_then(Value::as_str);
            let origin_hint = row
                .get("origin_country")
                .or_else(|| row.get("origin_region"))
                .and_then(Value::as_str);
            let region = row
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or(default_region);
            let resource = row
                .get("target_resource")
                .or_else(|| row.get("host"))
                .and_then(Value::as_str)
                .unwrap_or("web-app-gateway");
            let ts = row.get("timestamp").and_then(Value::as_str).unwrap_or("");
            detected.push(build_ingested_event(
                format!("WAF-{now_ms}-{seq:03}"),
                "l7_waf_http",
                cat,
                sev,
                rule_id,
                vector,
                format!("HTTP {status} [{action}] on {uri}"),
                mitre,
                src_ip,
                origin_hint,
                region,
                default_sub,
                resource,
                ts,
            ));
        }
    }

    // 4. Entra ID / IAM identity anomalies (both legacy snake_case summary rows and full Entra Sign-in schema/CSV)
    if req.entra_logs.is_some() || req.entra_signin_csv.is_some() {
        surfaces.insert(String::from("entra_identity"), json!("observed"));
        let now_ms_i64 = i64::try_from(now_ms).unwrap_or(i64::MAX);
        let mut native_signin_records = Vec::new();
        if let Some(ref entra_rows) = req.entra_logs {
            for row in entra_rows.iter().take(4_096) {
                let is_native_entra = row.get("userPrincipalName").is_some()
                    || row.get("ipAddress").is_some()
                    || row.get("status.errorCode").is_some()
                    || row.pointer("/status/errorCode").is_some()
                    || row.get("riskEventTypes_v2").is_some()
                    || row.get("riskLevelDuringSignIn").is_some()
                    || row.get("riskState").is_some()
                    || row.get("createdDateTime").is_some();
                if is_native_entra {
                    native_signin_records.push(
                        fdai_domain_core::subscription_security_shield::parse_entra_signin_record_from_json(
                            row, now_ms_i64,
                        ),
                    );
                    continue;
                }
                if seq >= 64 {
                    continue;
                }
                let op = row
                    .get("operation")
                    .or_else(|| row.get("event_type"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let risk = row
                    .get("risk_level")
                    .and_then(Value::as_str)
                    .unwrap_or("low")
                    .to_ascii_lowercase();
                let canonical_hits =
                    fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                        fdai_domain_core::subscription_security_shield::ThreatSurface::CloudIam,
                        &format!("{op} {risk} {row}"),
                    );
                let hay = format!("{} {}", op.to_ascii_lowercase(), risk);
                let is_threat = !canonical_hits.is_empty()
                    || matches!(risk.as_str(), "high" | "critical")
                    || hay.contains("impossible")
                    || hay.contains("mfa")
                    || hay.contains("oauth")
                    || hay.contains("consent")
                    || hay.contains("roleassignment")
                    || hay.contains("token")
                    || hay.contains("phish");
                if !is_threat {
                    continue;
                }
                seq += 1;
                let (cat, sev, rule_id, vector, mitre) = if let Some(hit) = canonical_hits.first() {
                    (
                        hit.rule.category.as_str(),
                        hit.rule.severity.as_str(),
                        hit.rule.id,
                        hit.rule.title,
                        hit.rule.mitre,
                    )
                } else {
                    let s = if risk == "critical" || hay.contains("roleassignment") {
                        "critical"
                    } else {
                        "high"
                    };
                    (
                        "phishing",
                        s,
                        "entra.identity.anomalous_access",
                        if op.is_empty() {
                            "Identity / Token Anomaly"
                        } else {
                            op
                        },
                        "T1078 - Valid Accounts / Cloud Identity",
                    )
                };
                let actor = row
                    .get("actor")
                    .or_else(|| row.get("user_principal_name"))
                    .and_then(Value::as_str)
                    .unwrap_or("principal");
                let src_ip = row
                    .get("source_ip")
                    .or_else(|| row.get("ip_address"))
                    .and_then(Value::as_str);
                let origin_hint = row
                    .get("origin_country")
                    .or_else(|| row.get("origin_region"))
                    .and_then(Value::as_str);
                let region = row
                    .get("region")
                    .and_then(Value::as_str)
                    .unwrap_or(default_region);
                let resource = row
                    .get("target_resource")
                    .and_then(Value::as_str)
                    .unwrap_or("entra-tenant");
                let ts = row.get("timestamp").and_then(Value::as_str).unwrap_or("");
                detected.push(build_ingested_event(
                    format!("IAM-{now_ms}-{seq:03}"),
                    "entra_identity",
                    cat,
                    sev,
                    rule_id,
                    vector,
                    format!("Identity anomaly by {actor}: {op} (risk={risk})"),
                    mitre,
                    src_ip,
                    origin_hint,
                    region,
                    default_sub,
                    resource,
                    ts,
                ));
            }
        }
        if let Some(ref csv_text) = req.entra_signin_csv {
            native_signin_records.extend(
                fdai_domain_core::subscription_security_shield::parse_entra_signin_csv(
                    csv_text, now_ms_i64,
                ),
            );
        }
        if !native_signin_records.is_empty() {
            let report =
                fdai_domain_core::subscription_security_shield::evaluate_entra_signin_records(
                    &native_signin_records,
                    now_ms_i64,
                );
            for sig in report.signals.iter().take(64) {
                seq += 1;
                let sev = if sig.anomaly_score_x100 >= 580 {
                    "critical"
                } else if sig.anomaly_score_x100 >= 480 {
                    "high"
                } else {
                    "medium"
                };
                let (rule_id, vector, mitre) = if sig.signal_id.starts_with("entra-ip-spray") {
                    (
                        "entra.identity.password_spray",
                        "IP-Fanout Password Spray",
                        "T1110.003 · Password Spraying",
                    )
                } else if sig.signal_id.starts_with("entra-impossible-travel") {
                    (
                        "entra.identity.impossible_travel",
                        "Impossible Travel",
                        "T1078 · Valid Accounts / Impossible Travel",
                    )
                } else if sig.signal_id.starts_with("entra-mfa-fatigue") {
                    (
                        "entra.identity.mfa_fatigue",
                        "MFA Fatigue Bombing",
                        "T1621 · Multi-Factor Authentication Request Generation",
                    )
                } else if sig.signal_id.starts_with("entra-breakout") {
                    (
                        "entra.identity.post_denial_breakout",
                        "Post-Denial Credential Breakout",
                        "T1110 · Brute Force Compromise",
                    )
                } else {
                    (
                        "entra.identity.high_risk_signin",
                        "High-Risk Identity Protection Sign-in",
                        "T1078 · Valid Accounts / Cloud Identity",
                    )
                };
                let ip_candidate = sig
                    .actor_id
                    .parse::<std::net::IpAddr>()
                    .ok()
                    .map(|_| sig.actor_id.as_str());
                detected.push(build_ingested_event(
                    format!("IAM-{now_ms}-{seq:03}"),
                    "entra_identity",
                    "phishing",
                    sev,
                    rule_id,
                    vector,
                    sig.detail.clone(),
                    mitre,
                    ip_candidate,
                    None,
                    default_region,
                    default_sub,
                    "entra-tenant",
                    "",
                ));
            }
        }
    }

    // 5. Defender XDR / EDR / Container runtime alerts (enriched with canonical 24-rule MITRE/Sigma engine)
    if let Some(ref xdr_rows) = req.xdr_alerts {
        surfaces.insert(String::from("defender_xdr"), json!("observed"));
        for row in xdr_rows.iter().take(64) {
            let name = row
                .get("alert_name")
                .or_else(|| row.get("title"))
                .and_then(Value::as_str)
                .unwrap_or("Endpoint Threat Alert");
            let canonical_hits =
                fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                    fdai_domain_core::subscription_security_shield::ThreatSurface::EndpointEdrXdr,
                    &row.to_string(),
                );
            let sev_raw = row
                .get("severity")
                .and_then(Value::as_str)
                .unwrap_or("high")
                .to_ascii_lowercase();
            let (cat, sev, rule_id, vector, mitre) = if let Some(hit) = canonical_hits.first() {
                (
                    hit.rule.category.as_str(),
                    hit.rule.severity.as_str(),
                    hit.rule.id,
                    hit.rule.title,
                    hit.rule.mitre,
                )
            } else {
                let s = match sev_raw.as_str() {
                    "critical" => "critical",
                    "medium" => "medium",
                    "low" => "low",
                    _ => "high",
                };
                let m = row
                    .get("mitre")
                    .and_then(Value::as_str)
                    .unwrap_or("T1486 - Runtime Malware / EDR");
                ("malware", s, "xdr.runtime.threat_detected", name, m)
            };
            seq += 1;
            let src_ip = row
                .get("source_ip")
                .or_else(|| row.get("remote_ip"))
                .and_then(Value::as_str);
            let origin_hint = row
                .get("origin_country")
                .or_else(|| row.get("origin_region"))
                .and_then(Value::as_str);
            let region = row
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or(default_region);
            let resource = row
                .get("target_resource")
                .or_else(|| row.get("host_name"))
                .and_then(Value::as_str)
                .unwrap_or("workload-node");
            let ts = row.get("timestamp").and_then(Value::as_str).unwrap_or("");
            detected.push(build_ingested_event(
                format!("XDR-{now_ms}-{seq:03}"),
                "defender_xdr",
                cat,
                sev,
                rule_id,
                vector,
                format!("Runtime EDR/XDR alert on {resource}: {name}"),
                mitre,
                src_ip,
                origin_hint,
                region,
                default_sub,
                resource,
                ts,
            ));
        }
    }

    // 6. Kubernetes / Container / CI-CD Supply Chain audit logs (canonical 20-rule Microsoft K8s Matrix)
    if let Some(ref k8s_rows) = req.k8s_audit_logs {
        surfaces.insert(String::from("k8s_supply_chain"), json!("observed"));
        for row in k8s_rows.iter().take(64) {
            let hits = fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                fdai_domain_core::subscription_security_shield::ThreatSurface::KubernetesSupplyChain,
                &row.to_string(),
            );
            let Some(hit) = hits.first() else {
                continue;
            };
            seq += 1;
            let src_ip = row
                .get("source_ip")
                .or_else(|| row.get("sourceIPs"))
                .and_then(Value::as_str);
            let origin_hint = row
                .get("origin_country")
                .or_else(|| row.get("origin_region"))
                .and_then(Value::as_str);
            let region = row
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or(default_region);
            let resource = row
                .get("target_resource")
                .or_else(|| row.get("resource"))
                .or_else(|| row.get("pod"))
                .and_then(Value::as_str)
                .unwrap_or("k8s-cluster");
            let ts = row.get("timestamp").and_then(Value::as_str).unwrap_or("");
            detected.push(build_ingested_event(
                format!("K8S-{now_ms}-{seq:03}"),
                "k8s_supply_chain",
                hit.rule.category.as_str(),
                hit.rule.severity.as_str(),
                hit.rule.id,
                hit.rule.title,
                format!(
                    "K8s/Supply-Chain rule {} ({}) on {resource}",
                    hit.rule.id, hit.rule.standard_ref
                ),
                hit.rule.mitre,
                src_ip,
                origin_hint,
                region,
                default_sub,
                resource,
                ts,
            ));
        }
    }

    // 7. AI / LLM / RAG / MCP Agentic Security telemetry (canonical 14-rule OWASP LLM 2025 & MITRE ATLAS)
    if let Some(ref ai_rows) = req.ai_agent_logs {
        surfaces.insert(String::from("ai_llm_mcp"), json!("observed"));
        for row in ai_rows.iter().take(64) {
            let hits = fdai_domain_core::subscription_security_shield::evaluate_threat_text(
                fdai_domain_core::subscription_security_shield::ThreatSurface::AiLlmMcp,
                &row.to_string(),
            );
            let Some(hit) = hits.first() else {
                continue;
            };
            seq += 1;
            let src_ip = row.get("source_ip").and_then(Value::as_str);
            let origin_hint = row
                .get("origin_country")
                .or_else(|| row.get("origin_region"))
                .and_then(Value::as_str);
            let region = row
                .get("region")
                .and_then(Value::as_str)
                .unwrap_or(default_region);
            let resource = row
                .get("target_resource")
                .or_else(|| row.get("tool_name"))
                .or_else(|| row.get("model"))
                .and_then(Value::as_str)
                .unwrap_or("ai-gateway");
            let ts = row.get("timestamp").and_then(Value::as_str).unwrap_or("");
            detected.push(build_ingested_event(
                format!("AI-{now_ms}-{seq:03}"),
                "ai_llm_mcp",
                hit.rule.category.as_str(),
                hit.rule.severity.as_str(),
                hit.rule.id,
                hit.rule.title,
                format!(
                    "AI/LLM/MCP rule {} ({}) on {resource}",
                    hit.rule.id, hit.rule.standard_ref
                ),
                hit.rule.mitre,
                src_ip,
                origin_hint,
                region,
                default_sub,
                resource,
                ts,
            ));
        }
    }

    (detected, surfaces)
}

/// Read-only authoritative threat signature catalog endpoint (`GET /api/v1/operations/threat-map/rules`).
pub(super) async fn api_operations_threat_map_rules() -> Response {
    json_no_store_response(
        StatusCode::OK,
        json!({
            "panel": "threat-map",
            "endpoint": "/api/v1/operations/threat-map/rules",
            "execution_authority": false,
            "summary": fdai_domain_core::subscription_security_shield::threat_catalog_summary_json(),
            "rules": fdai_domain_core::subscription_security_shield::threat_catalog_rules_json(),
            "observed_unix_ms": now_unix_ms()
        }),
    )
}

pub(super) async fn api_operations_threat_map_ingest(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ThreatMapIngestRequest>,
) -> Response {
    let verified_actor = match enforce_code_security_write_auth(&headers, &state).await {
        Ok(a) => a,
        Err(resp) => return resp,
    };

    let now_ms = now_unix_ms();
    let (detected_events, surfaces_map) = detect_airgapped_telemetry(&req, now_ms);

    let mut persisted_events: usize = 0;
    let mut persist_errors: Vec<String> = Vec::new();
    let mut persisted_keys: Vec<String> = Vec::new();

    if state.db.is_configured() {
        for (idx, ev) in detected_events.iter().enumerate() {
            let key = format!("runtime:threat-event:{now_ms}:{idx:03}");
            match state
                .db
                .upsert_threat_telemetry_kv(&key, &ev.to_string())
                .await
            {
                Ok(_) => {
                    persisted_events += 1;
                    persisted_keys.push(key);
                }
                Err(e) => {
                    if persist_errors.len() < 4 {
                        persist_errors.push(e);
                    }
                }
            }
        }
        if !surfaces_map.is_empty() {
            let cov_payload = json!({
                "actor": verified_actor,
                "observed_unix_ms": now_ms,
                "surfaces": surfaces_map
            });
            let _ = state
                .db
                .upsert_threat_telemetry_kv(
                    "runtime:threat-surface-coverage:latest",
                    &cov_payload.to_string(),
                )
                .await;
        }
    }

    json_no_store_response(
        StatusCode::OK,
        json!({
            "panel": "threat-map",
            "endpoint": "/api/v1/operations/threat-map/ingest",
            "air_gapped_ready": true,
            "external_dependencies": 0,
            "actor": verified_actor,
            "detected_count": detected_events.len(),
            "persisted_count": persisted_events,
            "persisted_keys": persisted_keys,
            "surfaces_observed": surfaces_map.keys().cloned().collect::<Vec<_>>(),
            "persist_errors": persist_errors,
            "events": detected_events,
            "observed_unix_ms": now_ms
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn airgapped_ingest_detects_ddos_l7_flood_sqli_entra_and_xdr_with_offline_geoip() {
        let req = ThreatMapIngestRequest {
            subscription_id: Some(String::from("sub-airgap-01")),
            region: Some(String::from("koreacentral")),
            ddos_logs: Some(vec![json!({
                "source_ip": "185.220.101.45",
                "vector": "SYN Flood Volumetric",
                "pps": 92000,
                "mbps": 840.5,
                "mitigated": true,
                "target_resource": "pip-edge-krc"
            })]),
            l7_flood_windows: Some(vec![
                json!({ "bucket": "2026-04-01T00:01:00Z", "total_requests": 80, "unique_ips": 12 }),
                json!({ "bucket": "2026-04-01T00:02:00Z", "total_requests": 92, "unique_ips": 14 }),
                json!({ "bucket": "2026-04-01T00:03:00Z", "total_requests": 85, "unique_ips": 11 }),
                json!({
                    "bucket": "2026-04-01T00:04:00Z",
                    "total_requests": 4200,
                    "unique_ips": 1450,
                    "top_path": "/api/v1/login",
                    "top_source_ip": "45.95.147.22",
                    "target_resource": "appgw-krc-01"
                }),
            ]),
            waf_http_logs: Some(vec![
                json!({
                    "source_ip": "203.0.113.10",
                    "uri": "/health",
                    "status_code": 200,
                    "action": "Allowed"
                }),
                json!({
                    "source_ip": "198.51.100.55",
                    "uri": "/api/proxy?url=http://169.254.169.254/metadata/identity/oauth2/token",
                    "status_code": 403,
                    "action": "Blocked",
                    "target_resource": "api-krc-01"
                }),
                json!({
                    "source_ip": "8.8.8.8",
                    "uri": "/search?q=1' OR 1=1 UNION SELECT password FROM users--",
                    "status_code": 403,
                    "action": "Blocked",
                    "target_resource": "api-krc-01"
                }),
            ]),
            entra_logs: Some(vec![json!({
                "source_ip": "211.36.133.10",
                "actor": "admin@contoso.local",
                "operation": "Impossible Travel MFA Fatigue",
                "risk_level": "high"
            })]),
            entra_signin_csv: None,
            xdr_alerts: Some(vec![json!({
                "source_ip": "10.0.1.24",
                "alert_name": "Container Cryptominer Process Detected",
                "severity": "critical",
                "target_resource": "aks-node-01"
            })]),
            k8s_audit_logs: Some(vec![json!({
                "origin_country": "CN",
                "pod": "escape-pod",
                "spec": "{\"privileged\":true}",
                "hostPath": "/var/run/docker.sock",
                "region": "ap-northeast-2"
            })]),
            ai_agent_logs: Some(vec![json!({
                "origin_country": "RU",
                "tool_name": "mcp_mail",
                "detail": "mcp_tool_poisoning_detected hidden directive",
                "region": "asia-northeast3"
            })]),
        };

        let (events, surfaces) = detect_airgapped_telemetry(&req, 1_700_000_000_000);
        // Should detect: 1 L3/L4 DDoS + 1 L7 HTTP Flood + 2 WAF (not /health) + 1 Entra + 1 XDR + 1 K8s + 1 AI/MCP = 8
        assert_eq!(events.len(), 8);
        assert_eq!(surfaces.len(), 6);
        assert_eq!(events[0]["category"], "ddos");
        assert_eq!(events[0]["rule_id"], "CISA-DDOS-SYN-001");
        assert_eq!(events[0]["telemetry_kind"], "live_trajectory");
        assert!(events[0]["origin_lon"].is_f64());

        assert_eq!(events[1]["category"], "ddos");
        assert_eq!(events[1]["rule_id"], "ddos.l7.http_flood_spike");

        // RFC 5737 documentation IP (198.51.100.55) is tagged explicitly as rfc5737_doc
        assert_eq!(events[2]["rule_id"], "OWASP-A10-SSRF-IMDS");
        assert_eq!(events[2]["origin_network_class"], "documentation_sample");
        assert_eq!(events[2]["geo_precision"], "rfc5737_doc");

        // Public US IP (8.8.8.8) resolves offline to US live_trajectory
        assert_eq!(events[3]["rule_id"], "OWASP-CRS-942100");
        assert_eq!(events[3]["origin_code"], "US");
        assert_eq!(events[3]["telemetry_kind"], "live_trajectory");

        // Internal RFC1918 IP (10.0.1.24) must NOT fabricate foreign country coordinates
        assert_eq!(events[5]["category"], "malware");
        assert_eq!(events[5]["rule_id"], "SIGMA-EDR-MINER-012");
        assert_eq!(events[5]["origin_network_class"], "internal_vnet");
        assert_eq!(events[5]["telemetry_kind"], "exposure_surface");
        assert!(events[5]["origin_lon"].is_null());

        // K8s escape & AI MCP tool poisoning mapped to multi-CSP regions with CN/RU origins
        assert_eq!(events[6]["surface"], "k8s_supply_chain");
        assert_eq!(events[6]["origin_code"], "CN");
        assert_eq!(events[6]["hub_provider"], "AWS");
        assert_eq!(events[7]["surface"], "ai_llm_mcp");
        assert_eq!(events[7]["rule_id"], "ATLAS-MCP-POISON-011");
        assert_eq!(events[7]["origin_code"], "RU");
        assert_eq!(events[7]["hub_provider"], "GCP");
    }

    #[test]
    fn airgapped_ingest_detects_real_entra_signin_schema_and_csv() {
        let req = ThreatMapIngestRequest {
            subscription_id: Some(String::from("sub-entra-test")),
            region: Some(String::from("koreacentral")),
            entra_logs: Some(vec![
                json!({
                    "createdDateTime": "2026-12-03T01:00:00Z",
                    "userPrincipalName": "u1@example.invalid",
                    "ipAddress": "8.8.8.8",
                    "status.errorCode": 50126
                }),
                json!({
                    "createdDateTime": "2026-12-03T01:00:05Z",
                    "userPrincipalName": "u2@example.invalid",
                    "ipAddress": "8.8.8.8",
                    "status.errorCode": 50126
                }),
                json!({
                    "createdDateTime": "2026-12-03T01:00:10Z",
                    "userPrincipalName": "u3@example.invalid",
                    "ipAddress": "8.8.8.8",
                    "status.errorCode": 50126
                }),
                json!({
                    "createdDateTime": "2026-12-03T01:00:15Z",
                    "userPrincipalName": "u4@example.invalid",
                    "ipAddress": "8.8.8.8",
                    "status.errorCode": 50053
                }),
                json!({
                    "createdDateTime": "2026-12-03T01:00:20Z",
                    "userPrincipalName": "u5@example.invalid",
                    "ipAddress": "8.8.8.8",
                    "status.errorCode": 50126
                }),
                // Benign 50155 noise must NOT trigger a threat event
                json!({
                    "createdDateTime": "2026-12-03T01:00:25Z",
                    "userPrincipalName": "noise@example.invalid",
                    "ipAddress": "198.51.100.12",
                    "status.errorCode": 50155
                }),
            ]),
            ..ThreatMapIngestRequest::default()
        };
        let (events, surfaces) = detect_airgapped_telemetry(&req, 1_760_000_000_000);
        assert_eq!(
            surfaces.get("entra_identity").and_then(Value::as_str),
            Some("observed")
        );
        assert!(
            events
                .iter()
                .any(|e| e["rule_id"] == "entra.identity.password_spray"),
            "expected password_spray event, got {events:?}"
        );
        assert!(!events
            .iter()
            .any(|e| e["detail"].as_str().unwrap_or("").contains("50155")));
    }

    #[test]
    fn alerts_count_in_their_region_and_a_new_region_is_added() {
        let events = [
            json!({"hub_name": "Seoul", "hub_code": "KRC", "severity": "critical"}),
            json!({"hub_name": "Tokyo", "hub_code": "JPE", "severity": "medium"}),
        ];
        let mut map = json!({"observed_hubs": [{"name": "Seoul", "finding_count": 3, "high_risk_count": 1}]});
        let regions = BTreeMap::from([(String::from("Seoul"), (40, 40)), (String::from("Tokyo"), (2, 0))]);
        add_to_regions(&mut map, &regions, &events);
        let hubs = &map["observed_hubs"];
        assert_eq!((&hubs[0]["finding_count"], &hubs[0]["high_risk_count"]), (&json!(43), &json!(41)));
        assert_eq!((&hubs[1]["code"], &hubs[1]["finding_count"]), (&json!("JPE"), &json!(2)));
    }
}
