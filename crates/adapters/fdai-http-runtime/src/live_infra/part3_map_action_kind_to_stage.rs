// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! SRP submodule `part3_map_action_kind_to_stage` split from `live_infra`.

#[allow(unused_imports)]
use super::*;


pub(super) fn map_action_kind_to_stage(action_kind: &str) -> (&'static str, &'static str) {
    let low = action_kind.to_ascii_lowercase();
    let phase = if low.contains("fail") || low.contains("error") || low.contains("timeout") || low.contains("unavailable") {
        "failed"
    } else if low.contains("request") || low.contains("begin") || low.contains("start") {
        "begin"
    } else {
        "done"
    };
    let stage = if low.contains("risk_gate") || low.contains("gate") || low.contains("hil.") {
        "gate"
    } else if low.contains("rca.") || low.contains("verify") || low.contains("compliant") {
        "verify"
    } else if low.contains("exec") || low.contains("remediat") {
        "execute"
    } else if low.contains("control_loop") || low.contains("route") {
        "route"
    } else if low.contains("observation") || low.contains("mimir") || low.contains("ingest") {
        "ingest"
    } else {
        "audit"
    };
    (stage, phase)
}

pub(super) fn normalize_kafka_record_to_stage_event(
    topic: &str,
    partition: i32,
    offset: i64,
    raw_value: &[u8],
) -> Value {
    let now = utc_rfc3339_now();
    if let Ok(mut parsed) = serde_json::from_slice::<Value>(raw_value) {
        if let Some(obj) = parsed.as_object_mut() {
            let valid_stage = obj
                .get("stage")
                .and_then(Value::as_str)
                .is_some_and(|s| matches!(s, "ingest" | "route" | "verify" | "gate" | "execute" | "audit"));
            let valid_phase = obj
                .get("phase")
                .and_then(Value::as_str)
                .is_some_and(|p| matches!(p, "begin" | "progress" | "done" | "failed"));
            if valid_stage && valid_phase {
                obj.entry(String::from("event_id"))
                    .or_insert_with(|| Value::String(format!("kafka-{topic}-{partition}-{offset}")));
                obj.entry(String::from("correlation_id"))
                    .or_insert_with(|| Value::String(format!("kafka-{partition}-{offset}")));
                obj.entry(String::from("ts")).or_insert_with(|| Value::String(now));
                obj.insert(
                    String::from("source"),
                    Value::String(String::from("runtime-observed")),
                );
                return parsed;
            }
            let event_id = obj
                .get("event_id")
                .or_else(|| obj.get("id"))
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or_else(|| format!("kafka-{topic}-{partition}-{offset}"));
            let corr = obj
                .get("correlation_id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .unwrap_or_else(|| event_id.clone());
            let action_kind = obj
                .get("action_kind")
                .or_else(|| obj.get("type"))
                .or_else(|| obj.get("kind"))
                .and_then(Value::as_str)
                .unwrap_or(topic);
            let (stage, phase) = map_action_kind_to_stage(action_kind);
            let ts = obj
                .get("ts")
                .or_else(|| obj.get("timestamp"))
                .and_then(Value::as_str)
                .map(String::from)
                .unwrap_or(now);
            return json!({
                "event_id": event_id,
                "correlation_id": corr,
                "stage": stage,
                "phase": phase,
                "source": "runtime-observed",
                "ts": ts,
                "detail": {
                    "topic": topic,
                    "partition": partition,
                    "offset": offset,
                    "action_kind": action_kind
                }
            });
        }
    }
    let preview = String::from_utf8_lossy(&raw_value[..raw_value.len().min(256)]).to_string();
    json!({
        "event_id": format!("kafka-{topic}-{partition}-{offset}"),
        "correlation_id": format!("kafka-{partition}-{offset}"),
        "stage": "ingest",
        "phase": "done",
        "source": "runtime-observed",
        "ts": now,
        "detail": {
            "topic": topic,
            "partition": partition,
            "offset": offset,
            "payload_preview": preview
        }
    })
}

pub(super) fn parse_query_params(query_str: &str) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for pair in query_str.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let dk = url_decode_param(k);
        let dv = url_decode_param(v);
        if !dk.is_empty() {
            map.insert(dk, dv);
        }
    }
    map
}

pub(crate) fn url_decode_param(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0_usize;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

pub(super) fn cell_str(row: &[Option<String>], idx: usize) -> &str {
    row.get(idx).and_then(|c| c.as_deref()).unwrap_or("")
}

pub(super) fn cell_u64(row: &[Option<String>], idx: usize) -> u64 {
    cell_str(row, idx).trim().parse::<u64>().unwrap_or(0)
}

pub(super) fn cell_i64(row: &[Option<String>], idx: usize) -> i64 {
    cell_str(row, idx).trim().parse::<i64>().unwrap_or(0)
}

pub(super) fn cell_rfc3339(row: &[Option<String>], idx: usize, fallback: &str) -> String {
    let s = cell_str(row, idx).trim();
    if s.contains('T') && (s.ends_with('Z') || s.contains('+')) {
        s.to_string()
    } else {
        fallback.to_string()
    }
}

pub(super) fn opt_non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() { None } else { Some(t.to_string()) }
}

pub(super) fn non_empty_or<'a>(s: &'a str, fallback: &'a str) -> &'a str {
    let t = s.trim();
    if t.is_empty() { fallback } else { t }
}

pub(super) fn normalize_mode(raw: &str) -> &'static str {
    if raw.eq_ignore_ascii_case("enforce") {
        "enforce"
    } else {
        "shadow"
    }
}

pub(super) fn utc_rfc3339_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hh = rem / 3600;
    let mm = (rem % 3600) / 60;
    let ss = rem % 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}
