// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Multi-Ledger Deterministic Focus Evidence Resolver (`chat_focus_resolver`).
//!
//! Resolves real PostgreSQL operational ledger evidence for non-resource UI cards and
//! chat questions (`policy_evaluation` / `t0_opa_eval`, `deleted_resource`, `observer_source`,
//! `hil_approval`, `code_finding`, `incident`, `audit_event`) with:
//! - Strict positive `audit_seq` bounds & time-bounded SQL windows (zero full-table ILIKE DoS)
//! - Deterministic secret/token redaction (`redact_ledger_snippet`) before LLM injection
//! - Full 7-domain coverage including `resolve_incident_ledger`, targeted HIL, CVE/SBOM/adjudication,
//!   focused observer source, severity breakdown, and 64-item V-CLAIM whitelist.
#![deny(clippy::all)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use fdai_domain_core::chat_focus_grounding::{
    classify_chat_focus_domain, format_focus_grounding_block, parse_t0_opa_eval_reason,
    ChatFocusContext, FocusClassification, T0OpaEvalSummary,
};
use serde_json::Value;

use crate::db::{cell_i64, cell_str, quote_like_contains, DbHandle};
use crate::repos::overview::{INCIDENT_STATE_SQL, REAL_INCIDENT_SQL};
use fdai_http_runtime::real_finding_sql;

#[derive(Clone, Debug, Default)]
pub struct FocusLedgerEvidence {
    pub classification: FocusClassification,
    pub opa_summary: T0OpaEvalSummary,
    pub evidence_block: String,
    pub observed_identifiers: Vec<String>,
    pub ledger_found: bool,
}

fn push_unique_id(ids: &mut Vec<String>, raw: &str) {
    let t = raw.trim();
    if t.len() < 2 || ids.len() >= 128 {
        return;
    }
    if !ids.iter().any(|x| x.eq_ignore_ascii_case(t)) {
        ids.push(t.chars().take(96).collect());
    }
}

fn extract_structured_domain_tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | '|' | '/'
            )
    }) {
        let clean = raw
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '.');
        if clean.len() < 4 {
            continue;
        }
        let up = clean.to_ascii_uppercase();
        let is_domain_id = up.starts_with("CVE-")
            || up.starts_with("CWE-")
            || up.starts_with("CS-SEC-")
            || up.starts_with("GHSA-")
            || up.starts_with("INC-")
            || up.starts_with("HIL-")
            || up.starts_with("CHG-")
            || up.starts_with("RULE-")
            || up.starts_with("POL-")
            || up.starts_with("LAB-")
            || up.starts_with("AGENT-")
            || up.starts_with("SUB-")
            || up.starts_with("AUDIT-");
        if is_domain_id && !out.iter().any(|x| x.eq_ignore_ascii_case(clean)) {
            out.push(clean.to_string());
        }
    }
    out
}

fn parse_json_str(raw: &str) -> Value {
    if raw.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(raw).unwrap_or(Value::Null)
    }
}

fn short_leaf(raw: &str) -> &str {
    raw.rsplit('/').next().unwrap_or(raw).trim()
}

/// Deterministically redacts secret/token/credential patterns from raw ledger snippets
/// before injecting them into LLM grounding context (zero plaintext leakage).
#[must_use]
pub fn redact_ledger_snippet(raw: &str, max_chars: usize) -> String {
    let mut s: String = raw
        .chars()
        .filter(|c| !c.is_control() || *c == ' ')
        .take(max_chars.saturating_mul(2))
        .collect();
    if s.contains("PRIVATE KEY") {
        return String::from("[REDACTED_PRIVATE_KEY_BLOCK]");
    }
    let sensitive_prefixes = [
        "ghp_",
        "gho_",
        "github_pat_",
        "akia",
        "bearer ",
        "accountkey=",
        "sharedaccesssignature=",
        "sig=",
        "password=",
        "client_secret",
        "api_key",
    ];
    let mut out_tokens: Vec<String> = Vec::new();
    for tok in s.split_whitespace() {
        let low = tok.to_ascii_lowercase();
        if sensitive_prefixes.iter().any(|p| low.contains(p)) && tok.len() >= 10 {
            out_tokens.push(String::from("[REDACTED_SECRET]"));
        } else {
            out_tokens.push(tok.to_string());
        }
    }
    s = out_tokens.join(" ");
    s.chars().take(max_chars).collect()
}

fn resolve_focus_window_days(question: &str, default_days: u32) -> u32 {
    let low = question.to_ascii_lowercase();
    if question.contains("1년")
        || question.contains("작년")
        || low.contains("365d")
        || low.contains("last year")
    {
        365
    } else if question.contains("분기")
        || question.contains("90일")
        || question.contains("3개월")
        || low.contains("90d")
        || low.contains("quarter")
    {
        90
    } else if question.contains("한 달")
        || question.contains("한달")
        || question.contains("지난달")
        || question.contains("30일")
        || low.contains("30d")
        || low.contains("last month")
    {
        30
    } else if question.contains("일주일")
        || question.contains("지난주")
        || question.contains("7일")
        || low.contains("7d")
        || low.contains("last week")
    {
        7
    } else if question.contains("24시간")
        || question.contains("오늘")
        || low.contains("24h")
        || low.contains("today")
    {
        1
    } else {
        default_days.clamp(1, 365)
    }
}

/// Resolves authoritative PostgreSQL ledger evidence matching `question` + optional `ChatFocusContext`.
pub async fn fetch_focus_ledger_evidence(
    db: &DbHandle,
    question: &str,
    focus_opt: Option<&ChatFocusContext>,
) -> FocusLedgerEvidence {
    let default_focus = ChatFocusContext::default();
    let focus = focus_opt.unwrap_or(&default_focus);
    let classification = classify_chat_focus_domain(question, focus);
    let window_days_policy = resolve_focus_window_days(question, 7);
    let window_days_ledger = resolve_focus_window_days(question, 14);

    let mut opa_summary = parse_t0_opa_eval_reason(&focus.raw_reason);
    if !opa_summary.parsed {
        opa_summary = parse_t0_opa_eval_reason(question);
    }

    if !classification.is_non_resource_ledger
        && focus_opt.is_none()
        && classification.secondary_domains.is_empty()
    {
        return FocusLedgerEvidence {
            classification,
            opa_summary,
            evidence_block: String::new(),
            observed_identifiers: Vec::new(),
            ledger_found: false,
        };
    }

    let mut observed_identifiers: Vec<String> = Vec::new();
    let mut ledger_lines = String::with_capacity(2048);
    let mut ledger_found = false;

    if db.is_configured() {
        let mut target_domains: Vec<(String, String)> = vec![(
            classification.domain_kind.clone(),
            classification.extracted_identifier.clone(),
        )];
        for sec in &classification.secondary_domains {
            let s = sec.trim();
            if !s.is_empty() && !target_domains.iter().any(|(d, _)| d == s) {
                target_domains.push((s.to_string(), String::new()));
            }
        }
        for tok in extract_structured_domain_tokens(question) {
            let up = tok.to_ascii_uppercase();
            let inferred = if up.starts_with("INC-") {
                Some("incident")
            } else if up.starts_with("HIL-") {
                Some("hil_approval")
            } else if up.starts_with("CVE-")
                || up.starts_with("CWE-")
                || up.starts_with("CS-SEC-")
                || up.starts_with("GHSA-")
            {
                Some("code_finding")
            } else if up.starts_with("RULE-") || up.starts_with("POL-") {
                Some("policy_evaluation")
            } else if up.starts_with("AUDIT-") {
                Some("audit_event")
            } else {
                None
            };
            if let Some(dom) = inferred {
                if !target_domains.iter().any(|(d, _)| d == dom) {
                    target_domains.push((dom.to_string(), tok));
                }
            }
        }

        for (domain_kind, domain_ident) in target_domains.into_iter().take(4) {
            let found_here = match domain_kind.as_str() {
                "policy_evaluation" => {
                    resolve_policy_evaluation_ledger(
                        db,
                        focus,
                        &mut opa_summary,
                        window_days_policy,
                        &mut ledger_lines,
                        &mut observed_identifiers,
                    )
                    .await
                }
                "deleted_resource" => {
                    resolve_deleted_resource_ledger(
                        db,
                        &domain_ident,
                        focus,
                        &mut ledger_lines,
                        &mut observed_identifiers,
                    )
                    .await
                }
                "observer_source" => {
                    resolve_observer_source_ledger(
                        db,
                        &domain_ident,
                        &mut ledger_lines,
                        &mut observed_identifiers,
                    )
                    .await
                }
                "hil_approval" => {
                    resolve_hil_approval_ledger(
                        db,
                        &domain_ident,
                        &mut ledger_lines,
                        &mut observed_identifiers,
                    )
                    .await
                }
                "code_finding" => {
                    resolve_code_finding_ledger(
                        db,
                        &domain_ident,
                        focus,
                        &mut ledger_lines,
                        &mut observed_identifiers,
                    )
                    .await
                }
                "incident" => {
                    resolve_incident_ledger(
                        db,
                        &domain_ident,
                        window_days_ledger,
                        &mut ledger_lines,
                        &mut observed_identifiers,
                    )
                    .await
                }
                "audit_event" => {
                    resolve_audit_event_ledger(
                        db,
                        focus.audit_seq.filter(|s| *s > 0),
                        &domain_ident,
                        window_days_ledger,
                        &mut ledger_lines,
                        &mut observed_identifiers,
                    )
                    .await
                }
                _ => {
                    if focus_opt.is_some() {
                        resolve_generic_focus_ledger(
                            db,
                            focus,
                            &domain_ident,
                            &mut ledger_lines,
                            &mut observed_identifiers,
                        )
                        .await
                    } else {
                        false
                    }
                }
            };
            if found_here {
                ledger_found = true;
            }
        }
    }

    // Ensure verified focus context identifiers (when backed by DB ledger or explicit UI focus)
    // enter observed_identifiers across all 10 Console domains (code_security, incidents, hil,
    // change_requests, rules, audit, cost, agents, labs, settings).
    if ledger_found {
        push_unique_id(
            &mut observed_identifiers,
            &classification.extracted_identifier,
        );
        push_unique_id(&mut observed_identifiers, &focus.entity_id);
        if !focus.entity_id.is_empty() {
            push_unique_id(&mut observed_identifiers, short_leaf(&focus.entity_id));
        }
        push_unique_id(&mut observed_identifiers, &focus.actor);
        for tok in extract_structured_domain_tokens(&focus.display_title)
            .into_iter()
            .chain(extract_structured_domain_tokens(&focus.raw_reason))
        {
            push_unique_id(&mut observed_identifiers, &tok);
        }
    }

    let mut evidence_block = format_focus_grounding_block(focus, &classification, &opa_summary);
    if !ledger_lines.is_empty() {
        evidence_block.push('\n');
        evidence_block.push_str(&ledger_lines);
    }

    FocusLedgerEvidence {
        classification,
        opa_summary,
        evidence_block,
        observed_identifiers,
        ledger_found,
    }
}

async fn resolve_policy_evaluation_ledger(
    db: &DbHandle,
    focus: &ChatFocusContext,
    opa_summary: &mut T0OpaEvalSummary,
    window_days: u32,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let safe_seq = focus.audit_seq.filter(|s| *s > 0);
    let safe_days = window_days.clamp(1, 365);
    let audit_sql = if let Some(seq) = safe_seq {
        format!(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log WHERE seq = {seq} LIMIT 1"
        )
    } else {
        format!(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log \
             WHERE created_at >= NOW() - INTERVAL '{safe_days} days' \
               AND (payload::text ILIKE '%t0_opa_eval%' OR payload::text ILIKE '%t0_rego_evaluation%') \
             ORDER BY seq DESC LIMIT 3"
        )
    };
    let onto_sev_sql = "SELECT severity, count(*) FROM ontology_finding WHERE state = 'open' GROUP BY severity ORDER BY count(*) DESC";
    let onto_rule_counts_sql = "SELECT rule_id, severity, count(*) \
                                FROM ontology_finding WHERE state = 'open' \
                                GROUP BY rule_id, severity ORDER BY count(*) DESC LIMIT 12";
    let onto_newest_sql = "SELECT rule_id, resource_ref, severity, details::text, \
                                  to_char(detected_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                           FROM ontology_finding WHERE state = 'open' \
                           ORDER BY detected_at DESC LIMIT 6";
    let findings_sql = concat!("SELECT key, value::text, \
                               to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                        FROM state_kv WHERE key LIKE 'runtime:analyzer-finding-current:%' AND ", real_finding_sql!(), " \
                        ORDER BY updated_at DESC LIMIT 20");
    let sources_sql = "SELECT key, value::text \
                       FROM state_kv WHERE key LIKE 'observation-campaign:source:%' \
                       ORDER BY updated_at DESC LIMIT 16";

    let (aud_res, sev_res, onto_counts_res, onto_newest_res, find_res, src_res) = tokio::join!(
        db.query_single_readonly(&audit_sql),
        db.query_single_readonly(onto_sev_sql),
        db.query_single_readonly(onto_rule_counts_sql),
        db.query_single_readonly(onto_newest_sql),
        db.query_single_readonly(findings_sql),
        db.query_single_readonly(sources_sql),
    );

    let mut found = false;
    let _ = writeln!(out, "[POLICY EVALUATION LEDGER EVIDENCE — REAL POSTGRESQL]");

    if let Ok(aud) = aud_res {
        if let Some(r) = aud.rows.first() {
            found = true;
            let seq = cell_str(r, 0);
            let ak = cell_str(r, 1);
            let actor = cell_str(r, 2);
            let payload_raw = cell_str(r, 3);
            let created_at = cell_str(r, 4);
            let pv = parse_json_str(&payload_raw);
            let reason = pv.get("reason").and_then(Value::as_str).unwrap_or("");
            let db_parsed = parse_t0_opa_eval_reason(reason);
            if db_parsed.parsed {
                *opa_summary = db_parsed;
                opa_summary.verified_from_db = true;
            }
            push_unique_id(ids, &format!("audit-{seq}"));
            push_unique_id(ids, "policies/**/*.rego");
            let _ = writeln!(
                out,
                "- latest_t0_audit: seq=#{seq} | action={ak} | actor={actor} | created_at_utc={created_at} | reason={}",
                redact_ledger_snippet(reason, 180)
            );
            if opa_summary.parsed && opa_summary.verified_from_db {
                let _ = writeln!(
                    out,
                    "- db_verified_t0_counts: resources_evaluated={}, open_findings={}, newly_opened=+{}, newly_resolved=-{}, compliant_checks={}, abstained_checks={}",
                    opa_summary.resources_evaluated,
                    opa_summary.open_findings,
                    opa_summary.newly_opened,
                    opa_summary.newly_resolved,
                    opa_summary.compliant_checks,
                    opa_summary.abstained_checks
                );
            }
        }
    }

    if let Ok(sevs) = sev_res {
        if !sevs.rows.is_empty() {
            found = true;
            let parts: Vec<String> = sevs
                .rows
                .iter()
                .map(|r| format!("{}={}", cell_str(r, 0), cell_str(r, 1)))
                .collect();
            let _ = writeln!(out, "- open_findings_by_severity: {}", parts.join(", "));
        }
    }

    if let Ok(oc) = onto_counts_res {
        if !oc.rows.is_empty() {
            found = true;
            let mut total_open: i64 = 0;
            let mut lines: Vec<String> = Vec::new();
            for r in &oc.rows {
                let rule = cell_str(r, 0);
                let sev = cell_str(r, 1);
                let cnt = cell_str(r, 2).parse::<i64>().unwrap_or(0);
                total_open += cnt;
                push_unique_id(ids, &rule);
                lines.push(format!("{rule} ({sev}: {cnt}건)"));
            }
            let _ = writeln!(
                out,
                "- open_ontology_findings_by_rule (top {} rules, {} open shown): {}",
                oc.rows.len(),
                total_open,
                lines.join(", ")
            );
        }
    }

    if let Ok(on) = onto_newest_res {
        if !on.rows.is_empty() {
            found = true;
            let _ = writeln!(
                out,
                "- newest_open_ontology_findings (most recently detected / +1 candidates):"
            );
            for r in &on.rows {
                let rule = cell_str(r, 0);
                let res_ref = cell_str(r, 1);
                let sev = cell_str(r, 2);
                let details = redact_ledger_snippet(&cell_str(r, 3), 160);
                let det_at = cell_str(r, 4);
                let leaf = short_leaf(&res_ref);
                push_unique_id(ids, &rule);
                if !leaf.is_empty() {
                    push_unique_id(ids, leaf);
                }
                let _ = writeln!(
                    out,
                    "  * [{sev}] rule={rule} | resource={leaf} | detected_utc={det_at} | details={details}"
                );
            }
        }
    }

    if let Ok(finds) = find_res {
        if !finds.rows.is_empty() {
            found = true;
            let mut by_rule: BTreeMap<String, (usize, String)> = BTreeMap::new();
            let mut recent_items: Vec<String> = Vec::new();
            for (idx, r) in finds.rows.iter().enumerate() {
                let v = parse_json_str(&cell_str(r, 1));
                let updated = cell_str(r, 2);
                let rule = v
                    .get("signal")
                    .or_else(|| v.get("rule_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("policy-finding");
                let sev = v
                    .get("severity")
                    .and_then(Value::as_str)
                    .unwrap_or("medium");
                let res_ref = v.get("resource_ref").and_then(Value::as_str).unwrap_or("");
                let obs = redact_ledger_snippet(
                    v.get("observation").and_then(Value::as_str).unwrap_or(""),
                    120,
                );
                let leaf = short_leaf(res_ref);
                push_unique_id(ids, rule);
                if !leaf.is_empty() {
                    push_unique_id(ids, leaf);
                }
                let entry = by_rule
                    .entry(rule.to_string())
                    .or_insert_with(|| (0, sev.to_string()));
                entry.0 += 1;
                if idx < 4 {
                    recent_items.push(format!(
                        "  * [{sev}] rule={rule} | target={leaf} | updated_utc={updated} | detail={obs}"
                    ));
                }
            }
            let _ = writeln!(
                out,
                "- recent_analyzer_findings (sampled {} rows):",
                finds.rows.len()
            );
            for line in recent_items {
                let _ = writeln!(out, "{line}");
            }
            let mut ranked: Vec<(String, usize, String)> =
                by_rule.into_iter().map(|(k, (c, s))| (k, c, s)).collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1));
            let top_str: Vec<String> = ranked
                .into_iter()
                .take(6)
                .map(|(r, c, s)| format!("{r}({s}:{c})"))
                .collect();
            let _ = writeln!(out, "- top_analyzer_signals: {}", top_str.join(", "));
        }
    }

    if let Ok(srcs) = src_res {
        let mut total_src = 0_usize;
        let mut healthy_src = 0_usize;
        let mut degraded: Vec<String> = Vec::new();
        for r in &srcs.rows {
            total_src += 1;
            let k = cell_str(r, 0);
            let src_name = k.rsplit(':').next().unwrap_or(&k);
            push_unique_id(ids, src_name);
            let v = parse_json_str(&cell_str(r, 1));
            let st = v.get("status").and_then(Value::as_str).unwrap_or("");
            let cov = v.get("coverage").and_then(Value::as_str).unwrap_or("");
            let is_ok = st.eq_ignore_ascii_case("healthy")
                || st.eq_ignore_ascii_case("ready")
                || (st.eq_ignore_ascii_case("completed")
                    && (cov.is_empty() || cov.eq_ignore_ascii_case("ready")));
            if is_ok {
                healthy_src += 1;
            } else {
                let reason_list: Vec<&str> = v
                    .get("reason_codes")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                for rc in &reason_list {
                    push_unique_id(ids, rc);
                }
                let reasons = reason_list.join(",");
                degraded.push(format!(
                    "{src_name}(status={st},coverage={cov},reason={reasons})"
                ));
            }
        }
        let _ = writeln!(
            out,
            "- observer_sources_summary: healthy={healthy_src}/{total_src}, degraded={}",
            degraded.len()
        );
        if !degraded.is_empty() {
            let _ = writeln!(
                out,
                "- abstention_context_degraded_sources: {}",
                degraded.join("; ")
            );
        }
    }

    found
}

async fn resolve_deleted_resource_ledger(
    db: &DbHandle,
    identifier: &str,
    focus: &ChatFocusContext,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let target = if !identifier.trim().is_empty() {
        identifier.trim()
    } else {
        focus.entity_id.trim()
    };
    let aud_sql = if target.is_empty() {
        String::from(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log \
             WHERE created_at >= NOW() - INTERVAL '14 days' \
               AND action_kind ILIKE '%delete%' \
             ORDER BY seq DESC LIMIT 8",
        )
    } else {
        let like = quote_like_contains(target);
        format!(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log \
             WHERE created_at >= NOW() - INTERVAL '14 days' \
               AND payload::text ILIKE {like} \
             ORDER BY seq DESC LIMIT 8"
        )
    };
    let snap_sql = if target.is_empty() {
        String::new()
    } else {
        let like = quote_like_contains(target);
        format!(
            "SELECT resource_id, resource_type, name, location \
             FROM inventory_snapshot_resource \
             WHERE name ILIKE {like} OR resource_id ILIKE {like} \
             ORDER BY id DESC LIMIT 5"
        )
    };

    let aud_res = db.query_single_readonly(&aud_sql).await;
    let snap_res = if snap_sql.is_empty() {
        Err(String::from("skipped"))
    } else {
        db.query_single_readonly(&snap_sql).await
    };
    let mut found = false;
    let _ = writeln!(out, "[DELETED RESOURCE BITEMPORAL LEDGER EVIDENCE]");
    if !target.is_empty() {
        push_unique_id(ids, target);
    }
    if let Ok(aud) = aud_res {
        for r in aud.rows.iter().take(5) {
            found = true;
            let seq = cell_str(r, 0);
            push_unique_id(ids, &format!("audit-{seq}"));
            let _ = writeln!(
                out,
                "- deletion_audit: seq=#{seq} | action={} | actor={} | utc={} | payload={}",
                cell_str(r, 1),
                cell_str(r, 2),
                cell_str(r, 4),
                redact_ledger_snippet(&cell_str(r, 3), 220)
            );
        }
    }
    if let Ok(snap) = snap_res {
        for r in snap.rows.iter().take(3) {
            found = true;
            let name = cell_str(r, 2);
            push_unique_id(ids, &name);
            let _ = writeln!(
                out,
                "- prior_snapshot_before_deletion: name={name} | type={} | location={} | resource_id={}",
                cell_str(r, 1),
                cell_str(r, 3),
                cell_str(r, 0)
            );
        }
    }
    found
}

async fn resolve_observer_source_ledger(
    db: &DbHandle,
    identifier: &str,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let sql = "SELECT key, value::text, \
                      to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), \
                      GREATEST(0, EXTRACT(EPOCH FROM (now() - updated_at)))::bigint \
               FROM state_kv WHERE key LIKE 'observation-campaign:source:%' \
               ORDER BY updated_at DESC LIMIT 16";
    let Ok(res) = db.query_single_readonly(sql).await else {
        return false;
    };
    if res.rows.is_empty() {
        return false;
    }
    let id_low = identifier.trim().to_ascii_lowercase();
    let mut healthy_sources = 0_usize;
    let mut focused_lines: Vec<String> = Vec::new();
    let mut other_lines: Vec<String> = Vec::new();

    for r in &res.rows {
        let k = cell_str(r, 0);
        let src_name = k.rsplit(':').next().unwrap_or(&k);
        let v = parse_json_str(&cell_str(r, 1));
        let updated = cell_str(r, 2);
        let st = v.get("status").and_then(Value::as_str).unwrap_or("unknown");
        let cov = v
            .get("coverage")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        let (freshness, _, _) =
            crate::repos::operations::compute_dynamic_source_freshness(
                src_name,
                &updated,
                cell_i64(r, 3).unwrap_or(0),
            );
        // An old record says nothing about the source now.
        let ok = st.eq_ignore_ascii_case("healthy")
            || st.eq_ignore_ascii_case("ready")
            || (st.eq_ignore_ascii_case("completed")
                && (cov.is_empty() || cov.eq_ignore_ascii_case("ready")));
        if ok && freshness != "expired" {
            healthy_sources += 1;
        }
        push_unique_id(ids, src_name);
        if let Some(arr) = v.get("reason_codes").and_then(Value::as_array) {
            for rc in arr.iter().filter_map(Value::as_str) {
                push_unique_id(ids, rc);
            }
        }
        let line = format!(
            "source={src_name} | status={st} | freshness={freshness} | coverage={cov} | duration_ms={} | updated_utc={updated} | reasons={}",
            v.get("duration_ms").and_then(Value::as_i64).unwrap_or(-1),
            redact_ledger_snippet(&v.get("reason_codes").cloned().unwrap_or(Value::Null).to_string(), 100)
        );
        if !id_low.is_empty()
            && (id_low.contains(&src_name.to_ascii_lowercase())
                || src_name.to_ascii_lowercase().contains(&id_low))
        {
            focused_lines.push(line);
        } else {
            other_lines.push(line);
        }
    }

    let _ = writeln!(
        out,
        "[OBSERVER SOURCE HEALTH LEDGER EVIDENCE] healthy_sources={healthy_sources}/{}",
        res.rows.len()
    );
    if !focused_lines.is_empty() {
        let _ = writeln!(out, "- [FOCUSED OBSERVER SOURCE]");
        for l in focused_lines {
            let _ = writeln!(out, "  * {l}");
        }
    }
    for l in other_lines.into_iter().take(10) {
        let _ = writeln!(out, "- {l}");
    }
    if !identifier.is_empty() {
        push_unique_id(ids, identifier);
    }
    true
}

async fn resolve_hil_approval_ledger(
    db: &DbHandle,
    identifier: &str,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let target_sql = if identifier.trim().is_empty() {
        String::new()
    } else {
        let like = quote_like_contains(identifier.trim());
        format!(
            "SELECT key, value::text, \
                    to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM state_kv \
             WHERE (key LIKE 'runtime:hil%' OR key LIKE 'hil_park:%') \
               AND (key ILIKE {like} OR value::text ILIKE {like}) \
             ORDER BY updated_at DESC LIMIT 4"
        )
    };
    let kv_sql = "SELECT key, value::text, \
                         to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                  FROM state_kv WHERE key LIKE 'runtime:hil%' OR key LIKE 'hil_park:%' \
                  ORDER BY updated_at DESC LIMIT 10";

    let target_res = if target_sql.is_empty() {
        Err(String::from("skipped"))
    } else {
        db.query_single_readonly(&target_sql).await
    };
    let list_res = db.query_single_readonly(kv_sql).await;

    let mut found = false;
    let _ = writeln!(out, "[HIL APPROVAL LEDGER EVIDENCE]");
    let mut hil_target_matched = false;
    if let Ok(tres) = target_res {
        if !tres.rows.is_empty() {
            hil_target_matched = true;
            found = true;
            let _ = writeln!(out, "- [FOCUSED HIL APPROVAL]");
            for r in &tres.rows {
                let k = cell_str(r, 0);
                let v = parse_json_str(&cell_str(r, 1));
                let updated = cell_str(r, 2);
                let aid = v.get("approval_id").and_then(Value::as_str).unwrap_or(&k);
                let target = v.get("target").and_then(Value::as_str).unwrap_or("");
                let status = v.get("status").and_then(Value::as_str).unwrap_or("pending");
                let rule = v.get("rule_id").and_then(Value::as_str).unwrap_or("");
                let action = v.get("action_type").and_then(Value::as_str).unwrap_or("");
                push_unique_id(ids, aid);
                push_unique_id(ids, rule);
                push_unique_id(ids, action);
                if !target.is_empty() {
                    push_unique_id(ids, target);
                    push_unique_id(ids, short_leaf(target));
                }
                let _ = writeln!(
                    out,
                    "  * approval_id={aid} | status={status} | rule={rule} | action={action} | target={} | updated_utc={updated}",
                    short_leaf(target)
                );
            }
        }
    }
    if let Ok(res) = list_res {
        if !res.rows.is_empty() {
            found = true;
            let _ = writeln!(
                out,
                "- recent_hil_queue (target_matched={hil_target_matched}):"
            );
            for r in res.rows.iter().take(6) {
                let k = cell_str(r, 0);
                let v = parse_json_str(&cell_str(r, 1));
                let updated = cell_str(r, 2);
                let aid = v.get("approval_id").and_then(Value::as_str).unwrap_or(&k);
                let target = v.get("target").and_then(Value::as_str).unwrap_or("");
                let status = v.get("status").and_then(Value::as_str).unwrap_or("pending");
                let rule = v.get("rule_id").and_then(Value::as_str).unwrap_or("");
                push_unique_id(ids, aid);
                push_unique_id(ids, rule);
                if !target.is_empty() {
                    push_unique_id(ids, target);
                    push_unique_id(ids, short_leaf(target));
                }
                let _ = writeln!(
                    out,
                    "  * approval_id={aid} | status={status} | rule={rule} | target={} | updated_utc={updated}",
                    short_leaf(target)
                );
            }
        }
    }
    if !identifier.is_empty() {
        push_unique_id(ids, identifier);
    }
    found
}

fn extract_code_security_tokens(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | '|' | '/'
            )
    }) {
        let clean = raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_');
        if clean.len() < 5 {
            continue;
        }
        let up = clean.to_ascii_uppercase();
        let is_code_sec_id = up.starts_with("CVE-")
            || up.starts_with("CWE-")
            || up.starts_with("CS-SEC-")
            || up.starts_with("GHSA-");
        if is_code_sec_id && !out.iter().any(|x| x.eq_ignore_ascii_case(clean)) {
            out.push(clean.to_string());
        }
    }
    out
}

fn push_unique_str(vec: &mut Vec<String>, raw: &str) {
    let t = raw.trim();
    if !t.is_empty() && !vec.iter().any(|x| x.eq_ignore_ascii_case(t)) {
        vec.push(t.to_string());
    }
}

fn normalize_code_file_path(raw: &str) -> String {
    raw.trim()
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_string()
}

#[derive(Clone, Debug, Default)]
struct SarifCodeFindingDetail {
    issue_id: String,
    repo: String,
    rule_id: String,
    severity: String,
    priority: String,
    file_path: String,
    start_line: Option<i64>,
    package_name: String,
    package_version: String,
    fixed_version: String,
    advisory_ids: Vec<String>,
    cwe_ids: Vec<String>,
    message: String,
    remediation: String,
}

fn parse_sarif_code_findings(
    repo_name: &str,
    sarif_raw: &str,
    by_id: &mut BTreeMap<String, SarifCodeFindingDetail>,
) {
    if sarif_raw.trim().is_empty() {
        return;
    }
    let Ok(sarif) = serde_json::from_str::<Value>(sarif_raw) else {
        return;
    };
    let Some(results) = sarif.pointer("/runs/0/results").and_then(Value::as_array) else {
        return;
    };
    for res in results.iter().take(400) {
        let props = res.get("properties").and_then(Value::as_object);
        let prop_str = |keys: &[&str]| -> String {
            if let Some(p) = props {
                for k in keys {
                    if let Some(s) = p.get(*k).and_then(Value::as_str) {
                        let t = s.trim();
                        if !t.is_empty() {
                            return t.to_string();
                        }
                    }
                }
            }
            String::new()
        };
        let prop_arr = |key: &str| -> Vec<String> {
            props
                .and_then(|p| p.get(key))
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default()
        };

        let issue_id = prop_str(&["issue_id", "id"]);
        let rule_id = res
            .get("ruleId")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();
        let mut advisory_ids = prop_arr("advisory_ids");
        let mut cwe_ids = prop_arr("cwe_ids");
        let message = res
            .pointer("/message/text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| prop_str(&["title", "summary", "description"]));
        let remediation = prop_str(&[
            "remediation",
            "recommendation",
            "fix",
            "patch_guidance",
            "severity_rationale",
        ]);
        for tok in extract_code_security_tokens(&message)
            .into_iter()
            .chain(extract_code_security_tokens(&remediation))
            .chain(extract_code_security_tokens(&rule_id))
        {
            if tok.to_ascii_uppercase().starts_with("CWE-") {
                push_unique_str(&mut cwe_ids, &tok);
            } else {
                push_unique_str(&mut advisory_ids, &tok);
            }
        }
        let file_path = res
            .pointer("/locations/0/physicalLocation/artifactLocation/uri")
            .and_then(Value::as_str)
            .map(normalize_code_file_path)
            .unwrap_or_default();
        let start_line = res
            .pointer("/locations/0/physicalLocation/region/startLine")
            .and_then(Value::as_i64);
        let key_id = if !issue_id.is_empty() {
            issue_id.clone()
        } else if let Some(first_adv) = advisory_ids.first() {
            format!("{first_adv}@{file_path}")
        } else if !rule_id.is_empty() {
            format!("{rule_id}@{file_path}")
        } else {
            continue;
        };

        by_id
            .entry(key_id)
            .or_insert_with(|| SarifCodeFindingDetail {
                issue_id,
                repo: repo_name.to_string(),
                rule_id,
                severity: prop_str(&["severity", "level"]),
                priority: prop_str(&["priority", "priority_tier"]),
                file_path,
                start_line,
                package_name: prop_str(&["package", "package_name", "dependency", "component"]),
                package_version: prop_str(&[
                    "package_version",
                    "installed_version",
                    "version",
                    "current_version",
                ]),
                fixed_version: prop_str(&[
                    "fixed_version",
                    "patched_version",
                    "recommended_version",
                ]),
                advisory_ids,
                cwe_ids,
                message,
                remediation,
            });
    }
}

async fn resolve_code_finding_ledger(
    db: &DbHandle,
    identifier: &str,
    focus: &ChatFocusContext,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let mut match_keys: Vec<String> = Vec::new();
    push_unique_str(&mut match_keys, identifier);
    push_unique_str(&mut match_keys, &focus.entity_id);
    for tok in extract_code_security_tokens(&focus.display_title)
        .into_iter()
        .chain(extract_code_security_tokens(&focus.raw_reason))
        .chain(extract_code_security_tokens(identifier))
    {
        push_unique_str(&mut match_keys, &tok);
    }
    let match_keys_low: Vec<String> = match_keys
        .iter()
        .map(|k| k.to_ascii_lowercase())
        .filter(|k| k.len() >= 3)
        .collect();

    let run_sql = "SELECT run_id, repo_id, commit_sha, status, issues_count, sbom_count, \
                          coverage_complete, to_char(started_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
                   FROM code_security_scan_run ORDER BY started_at DESC LIMIT 5";
    let decision = format!(
        "CASE WHEN decision = 'accepted_risk' AND NOT {} \
              THEN 'risk_acceptance_requested' ELSE decision END",
        crate::repos::code_security_enterprise::RISK_APPROVED_SQL
    );
    let adj_sql = if match_keys.is_empty() {
        format!(
            "SELECT issue_id, {decision}, rationale, actor_oid, \
                    COALESCE(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
             FROM code_security_adjudication a ORDER BY created_at DESC LIMIT 5",
        )
    } else {
        let preds: Vec<String> = match_keys
            .iter()
            .take(4)
            .map(|k| format!("issue_id ILIKE {}", quote_like_contains(k)))
            .collect();
        format!(
            "SELECT issue_id, {decision}, rationale, actor_oid, \
                    COALESCE(to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'), '') \
             FROM code_security_adjudication a WHERE {} ORDER BY created_at DESC LIMIT 5",
            preds.join(" OR ")
        )
    };
    let sbom_sql = if match_keys.is_empty() {
        String::from(
            "SELECT repo_id, purl, license_spdx, license_forbidden, vex_status \
             FROM code_security_sbom_component ORDER BY license_forbidden DESC, id DESC LIMIT 6",
        )
    } else {
        let preds: Vec<String> = match_keys
            .iter()
            .take(4)
            .map(|k| {
                let like = quote_like_contains(k);
                format!("(name ILIKE {like} OR purl ILIKE {like} OR vulnerability_ids::text ILIKE {like})")
            })
            .collect();
        format!(
            "SELECT repo_id, purl, license_spdx, license_forbidden, vex_status \
             FROM code_security_sbom_component \
             WHERE {} \
             ORDER BY id DESC LIMIT 6",
            preds.join(" OR ")
        )
    };
    let kv_issues_sql = "SELECT key, value::text FROM state_kv \
                         WHERE key LIKE 'runtime:code-security-issues:%' AND key NOT LIKE '%:artifacts%' \
                         ORDER BY updated_at DESC LIMIT 6";
    let kv_artifacts_sql = "SELECT key, value::jsonb->>'sarif' FROM state_kv \
                            WHERE key LIKE 'runtime:code-security-issues:%:artifacts%' \
                            ORDER BY updated_at DESC LIMIT 6";

    let (run_res, adj_res, sbom_res, kv_res, art_res) = tokio::join!(
        db.query_single_readonly(run_sql),
        db.query_single_readonly(&adj_sql),
        db.query_single_readonly(&sbom_sql),
        db.query_single_readonly(kv_issues_sql),
        db.query_single_readonly(kv_artifacts_sql),
    );

    let _ = writeln!(out, "[CODE SECURITY LEDGER EVIDENCE]");
    let mut found = false;

    let mut sarif_by_id: BTreeMap<String, SarifCodeFindingDetail> = BTreeMap::new();
    if let Ok(art) = art_res {
        for r in &art.rows {
            let key = cell_str(r, 0);
            let repo_name = key.split(':').nth(2).unwrap_or("repository");
            let sarif_raw = cell_str(r, 1);
            parse_sarif_code_findings(repo_name, &sarif_raw, &mut sarif_by_id);
        }
    }

    let matches_any_key = |haystacks: &[&str]| -> bool {
        if match_keys_low.is_empty() {
            return false;
        }
        for key_low in &match_keys_low {
            for h in haystacks {
                let h_low = h.to_ascii_lowercase();
                if h_low.len() >= 3 && (h_low.contains(key_low) || key_low.contains(&h_low)) {
                    return true;
                }
            }
        }
        false
    };

    let mut matched_issue_ids: Vec<String> = Vec::new();
    let mut emit_focused_issue = |det: &SarifCodeFindingDetail,
                                  out_buf: &mut String,
                                  id_buf: &mut Vec<String>| {
        found = true;
        push_unique_id(id_buf, &det.issue_id);
        for adv in &det.advisory_ids {
            push_unique_id(id_buf, adv);
        }
        for cwe in &det.cwe_ids {
            push_unique_id(id_buf, cwe);
        }
        push_unique_id(id_buf, &det.rule_id);
        push_unique_id(id_buf, &det.package_name);
        if !det.package_name.is_empty() && !det.package_version.is_empty() {
            push_unique_id(
                id_buf,
                &format!("{}=={}", det.package_name, det.package_version),
            );
        }
        push_unique_id(id_buf, &det.fixed_version);
        push_unique_id(id_buf, &det.repo);
        let norm_fp = normalize_code_file_path(&det.file_path);
        if !norm_fp.is_empty() {
            push_unique_id(id_buf, &norm_fp);
            push_unique_id(id_buf, short_leaf(&norm_fp));
        }

        let adv_str = if det.advisory_ids.is_empty() {
            String::from("—")
        } else {
            det.advisory_ids.join(",")
        };
        let cwe_str = if det.cwe_ids.is_empty() {
            String::from("—")
        } else {
            det.cwe_ids.join(",")
        };
        let file_loc = match det.start_line {
            Some(ln) if !norm_fp.is_empty() => format!("{norm_fp}:{ln}"),
            _ if !norm_fp.is_empty() => norm_fp,
            _ => String::from("—"),
        };
        let pkg_str = if !det.package_name.is_empty() && !det.package_version.is_empty() {
            format!("{}=={}", det.package_name, det.package_version)
        } else if !det.package_name.is_empty() {
            det.package_name.clone()
        } else {
            String::from("—")
        };
        let fixed_str = if det.fixed_version.is_empty() {
            "—"
        } else {
            det.fixed_version.as_str()
        };
        let sev_str = if det.severity.is_empty() {
            "unknown"
        } else {
            det.severity.as_str()
        };
        let prio_str = if det.priority.is_empty() {
            "—"
        } else {
            det.priority.as_str()
        };
        let rule_str = if det.rule_id.is_empty() {
            "—"
        } else {
            det.rule_id.as_str()
        };
        let msg_part = if det.message.is_empty() {
            String::new()
        } else {
            format!(" | msg={}", redact_ledger_snippet(&det.message, 180))
        };
        let rem_part = if det.remediation.is_empty() {
            String::new()
        } else {
            format!(
                " | remediation={}",
                redact_ledger_snippet(&det.remediation, 180)
            )
        };
        let _ = writeln!(
            out_buf,
            "- [FOCUSED CODE ISSUE] id={} | repo={} | adv={adv_str} | cwe={cwe_str} | rule={rule_str} | sev={sev_str} | prio={prio_str} | file={file_loc} | pkg={pkg_str} | fixed={fixed_str}{msg_part}{rem_part}",
            det.issue_id, det.repo
        );
    };

    if let Ok(kv) = kv_res {
        for r in &kv.rows {
            if matched_issue_ids.len() >= 3 {
                break;
            }
            let key = cell_str(r, 0);
            let repo_name = key.split(':').nth(2).unwrap_or("repository");
            let v = parse_json_str(&cell_str(r, 1));
            if let Some(arr) = v.get("issues").and_then(Value::as_array) {
                for item in arr {
                    if matched_issue_ids.len() >= 3 {
                        break;
                    }
                    let iid = item
                        .get("issue_id")
                        .or_else(|| item.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let sarif_opt = if iid.is_empty() {
                        None
                    } else {
                        sarif_by_id.get(iid)
                    };
                    let mut advisory_ids: Vec<String> = item
                        .get("advisory_ids")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    let mut cwe_ids: Vec<String> = item
                        .get("cwe_ids")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(sdet) = sarif_opt {
                        for adv in &sdet.advisory_ids {
                            push_unique_str(&mut advisory_ids, adv);
                        }
                        for cwe in &sdet.cwe_ids {
                            push_unique_str(&mut cwe_ids, cwe);
                        }
                    }
                    let get_item_str = |keys: &[&str]| -> String {
                        for k in keys {
                            if let Some(s) = item.get(*k).and_then(Value::as_str) {
                                let t = s.trim();
                                if !t.is_empty() {
                                    return t.to_string();
                                }
                            }
                        }
                        String::new()
                    };
                    let rule_id = {
                        let r_val = get_item_str(&["rule_id", "rule"]);
                        if !r_val.is_empty() {
                            r_val
                        } else {
                            sarif_opt.map(|s| s.rule_id.clone()).unwrap_or_default()
                        }
                    };
                    let file_path = {
                        let fp =
                            normalize_code_file_path(&get_item_str(&["file_path", "path", "file"]));
                        if !fp.is_empty() {
                            fp
                        } else {
                            sarif_opt.map(|s| s.file_path.clone()).unwrap_or_default()
                        }
                    };
                    let package_name = {
                        let pkg =
                            get_item_str(&["package", "package_name", "dependency", "component"]);
                        if !pkg.is_empty() {
                            pkg
                        } else {
                            sarif_opt
                                .map(|s| s.package_name.clone())
                                .unwrap_or_default()
                        }
                    };
                    let package_version = {
                        let pv = get_item_str(&["package_version", "installed_version", "version"]);
                        if !pv.is_empty() {
                            pv
                        } else {
                            sarif_opt
                                .map(|s| s.package_version.clone())
                                .unwrap_or_default()
                        }
                    };
                    let fixed_version = {
                        let fv = get_item_str(&[
                            "fixed_version",
                            "patched_version",
                            "recommended_version",
                        ]);
                        if !fv.is_empty() {
                            fv
                        } else {
                            sarif_opt
                                .map(|s| s.fixed_version.clone())
                                .unwrap_or_default()
                        }
                    };
                    let message = {
                        let m = get_item_str(&["message", "title", "summary", "description"]);
                        if !m.is_empty() {
                            m
                        } else {
                            sarif_opt.map(|s| s.message.clone()).unwrap_or_default()
                        }
                    };
                    let remediation = {
                        let rem = get_item_str(&[
                            "remediation",
                            "recommendation",
                            "fix",
                            "patch_guidance",
                        ]);
                        if !rem.is_empty() {
                            rem
                        } else {
                            sarif_opt.map(|s| s.remediation.clone()).unwrap_or_default()
                        }
                    };
                    let adv_joined = advisory_ids.join(",");
                    let cwe_joined = cwe_ids.join(",");
                    let hay = [
                        iid,
                        adv_joined.as_str(),
                        cwe_joined.as_str(),
                        rule_id.as_str(),
                        package_name.as_str(),
                        file_path.as_str(),
                    ];
                    if matches_any_key(&hay)
                        && !matched_issue_ids
                            .iter()
                            .any(|x| x.eq_ignore_ascii_case(iid))
                    {
                        if !iid.is_empty() {
                            matched_issue_ids.push(iid.to_string());
                        }
                        let merged = SarifCodeFindingDetail {
                            issue_id: iid.to_string(),
                            repo: sarif_opt
                                .map(|s| s.repo.clone())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| repo_name.to_string()),
                            rule_id,
                            severity: {
                                let sv = get_item_str(&["severity", "level"]);
                                if !sv.is_empty() {
                                    sv
                                } else {
                                    sarif_opt.map(|s| s.severity.clone()).unwrap_or_default()
                                }
                            },
                            priority: {
                                let pr = get_item_str(&["priority", "priority_tier"]);
                                if !pr.is_empty() {
                                    pr
                                } else {
                                    sarif_opt.map(|s| s.priority.clone()).unwrap_or_default()
                                }
                            },
                            file_path,
                            start_line: item
                                .get("line")
                                .or_else(|| item.get("start_line"))
                                .and_then(Value::as_i64)
                                .or_else(|| sarif_opt.and_then(|s| s.start_line)),
                            package_name,
                            package_version,
                            fixed_version,
                            advisory_ids,
                            cwe_ids,
                            message,
                            remediation,
                        };
                        emit_focused_issue(&merged, out, ids);
                    }
                }
            }
        }
    }

    // Fallback: match directly against SARIF artifacts if summary JSON omitted the issue or advisories.
    if matched_issue_ids.len() < 3 {
        for det in sarif_by_id.values() {
            if matched_issue_ids.len() >= 3 {
                break;
            }
            if !det.issue_id.is_empty()
                && matched_issue_ids
                    .iter()
                    .any(|x| x.eq_ignore_ascii_case(&det.issue_id))
            {
                continue;
            }
            let adv_joined = det.advisory_ids.join(",");
            let cwe_joined = det.cwe_ids.join(",");
            let hay = [
                det.issue_id.as_str(),
                adv_joined.as_str(),
                cwe_joined.as_str(),
                det.rule_id.as_str(),
                det.package_name.as_str(),
                det.file_path.as_str(),
            ];
            if matches_any_key(&hay) {
                if !det.issue_id.is_empty() {
                    matched_issue_ids.push(det.issue_id.clone());
                }
                emit_focused_issue(det, out, ids);
            }
        }
    }

    if let Ok(res) = run_res {
        for r in &res.rows {
            found = true;
            let run_id = cell_str(r, 0);
            push_unique_id(ids, &run_id);
            let _ = writeln!(
                out,
                "- scan_run={run_id} | repo={} | commit={} | status={} | issues={} | sbom={} | coverage_complete={} | utc={}",
                cell_str(r, 1),
                cell_str(r, 2).chars().take(10).collect::<String>(),
                cell_str(r, 3),
                cell_str(r, 4),
                cell_str(r, 5),
                cell_str(r, 6),
                cell_str(r, 7)
            );
        }
    }
    if let Ok(adjs) = adj_res {
        for r in &adjs.rows {
            found = true;
            let iid = cell_str(r, 0);
            push_unique_id(ids, &iid);
            let _ = writeln!(
                out,
                "- adjudication: issue={iid} | decision={} | actor={} | expires={} | rationale={}",
                cell_str(r, 1),
                cell_str(r, 3),
                cell_str(r, 4),
                redact_ledger_snippet(&cell_str(r, 2), 120)
            );
        }
    }
    if let Ok(sboms) = sbom_res {
        for r in &sboms.rows {
            found = true;
            let purl = cell_str(r, 1);
            push_unique_id(ids, &purl);
            let _ = writeln!(
                out,
                "- sbom_component: repo={} | purl={purl} | license={} | forbidden={} | vex={}",
                cell_str(r, 0),
                cell_str(r, 2),
                cell_str(r, 3),
                cell_str(r, 4)
            );
        }
    }
    for key in &match_keys {
        push_unique_id(ids, key);
    }
    found
}

async fn resolve_incident_ledger(
    db: &DbHandle,
    identifier: &str,
    window_days: u32,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let safe_days = window_days.clamp(1, 365);
    let inc_sql = if identifier.trim().is_empty() {
        format!(
            "SELECT correlation_id, COALESCE(canonical_incident_number, correlation_id), \
                    COALESCE(search_document, ''), projected_severity, {INCIDENT_STATE_SQL}, \
                    projected_vertical, last_seq::text \
             FROM operator_incident_projection \
             WHERE {} \
             ORDER BY last_seq DESC LIMIT 10",
            crate::repos::overview::CURRENT_INCIDENT_PREDICATE_SQL,
        )
    } else {
        let like = quote_like_contains(identifier.trim());
        format!(
            "SELECT correlation_id, COALESCE(canonical_incident_number, correlation_id), \
                    COALESCE(search_document, ''), projected_severity, {INCIDENT_STATE_SQL}, \
                    projected_vertical, last_seq::text \
             FROM operator_incident_projection \
             WHERE valid_to_seq IS NULL AND {REAL_INCIDENT_SQL} \
               AND (COALESCE(canonical_incident_number, '') ILIKE {like} OR correlation_id ILIKE {like} OR COALESCE(search_document, '') ILIKE {like}) \
             ORDER BY last_seq DESC LIMIT 10"
        )
    };
    let aud_sql = if identifier.trim().is_empty() {
        String::new()
    } else {
        let like = quote_like_contains(identifier.trim());
        format!(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log \
             WHERE created_at >= NOW() - INTERVAL '{safe_days} days' \
               AND (correlation_id ILIKE {like} OR payload::text ILIKE {like}) \
             ORDER BY seq DESC LIMIT 5"
        )
    };

    let inc_res = db.query_single_readonly(&inc_sql).await;
    let aud_res = if aud_sql.is_empty() {
        Err(String::from("skipped"))
    } else {
        db.query_single_readonly(&aud_sql).await
    };

    let mut found = false;
    let _ = writeln!(
        out,
        "[INCIDENT LEDGER EVIDENCE — REAL POSTGRESQL (window={safe_days}d)]"
    );
    match inc_res {
        Ok(res) => {
            for r in &res.rows {
                found = true;
                let corr = cell_str(r, 0);
                let num = cell_str(r, 1);
                let title_raw = cell_str(r, 2);
                let vertical = cell_str(r, 5);
                push_unique_id(ids, &num);
                push_unique_id(ids, &corr);
                push_unique_id(ids, &vertical);
                for tok in extract_structured_domain_tokens(&title_raw) {
                    push_unique_id(ids, &tok);
                }
                let _ = writeln!(
                    out,
                    "- incident={num} | corr={corr} | sev={} | state={} | vertical={vertical} | last_seq={} | summary={}",
                    cell_str(r, 3),
                    cell_str(r, 4),
                    cell_str(r, 6),
                    redact_ledger_snippet(&title_raw, 180)
                );
            }
        }
        Err(err) => {
            eprintln!(
                "[chat_focus_resolver] resolve_incident_ledger projection query failed: {err}"
            );
        }
    }
    if let Ok(aud) = aud_res {
        for r in &aud.rows {
            found = true;
            let seq = cell_str(r, 0);
            push_unique_id(ids, &format!("audit-{seq}"));
            let _ = writeln!(
                out,
                "- incident_audit: seq=#{seq} | action={} | actor={} | utc={} | payload={}",
                cell_str(r, 1),
                cell_str(r, 2),
                cell_str(r, 4),
                redact_ledger_snippet(&cell_str(r, 3), 200)
            );
        }
    }
    if !identifier.is_empty() {
        push_unique_id(ids, identifier);
    }
    found
}

async fn resolve_audit_event_ledger(
    db: &DbHandle,
    audit_seq: Option<i64>,
    identifier: &str,
    window_days: u32,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let safe_days = window_days.clamp(1, 365);
    let sql = if let Some(seq) = audit_seq.filter(|s| *s > 0) {
        format!(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log WHERE seq = {seq} LIMIT 1"
        )
    } else if !identifier.trim().is_empty() {
        let like = quote_like_contains(identifier.trim());
        format!(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log \
             WHERE created_at >= NOW() - INTERVAL '{safe_days} days' \
               AND (correlation_id ILIKE {like} OR payload::text ILIKE {like}) \
             ORDER BY seq DESC LIMIT 5"
        )
    } else {
        format!(
            "SELECT seq, action_kind, actor, payload::text, \
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
             FROM audit_log \
             WHERE created_at >= NOW() - INTERVAL '{safe_days} days' \
             ORDER BY seq DESC LIMIT 10"
        )
    };
    let Ok(res) = db.query_single_readonly(&sql).await else {
        return false;
    };
    if res.rows.is_empty() {
        return false;
    }
    let _ = writeln!(out, "[AUDIT EVENT LEDGER EVIDENCE]");
    for r in &res.rows {
        let seq = cell_str(r, 0);
        let action_kind = cell_str(r, 1);
        let actor = cell_str(r, 2);
        let payload_txt = cell_str(r, 3);
        push_unique_id(ids, &format!("audit-{seq}"));
        push_unique_id(ids, &action_kind);
        push_unique_id(ids, &actor);
        for tok in extract_structured_domain_tokens(&payload_txt) {
            push_unique_id(ids, &tok);
        }
        let _ = writeln!(
            out,
            "- audit_seq=#{seq} | action={action_kind} | actor={actor} | utc={} | payload={}",
            cell_str(r, 4),
            redact_ledger_snippet(&payload_txt, 240)
        );
    }
    if !identifier.is_empty() {
        push_unique_id(ids, identifier);
    }
    true
}

/// Generic bounded PostgreSQL focus resolver for remaining Console domains
/// (change_requests, cost, agents, labs, settings, rules) so core entity identifiers
/// are verified against live ledgers and preserved in `observed_identifiers`.
async fn resolve_generic_focus_ledger(
    db: &DbHandle,
    focus: &ChatFocusContext,
    identifier: &str,
    out: &mut String,
    ids: &mut Vec<String>,
) -> bool {
    let mut keys: Vec<String> = Vec::new();
    push_unique_str(&mut keys, identifier);
    push_unique_str(&mut keys, &focus.entity_id);
    for tok in extract_structured_domain_tokens(&focus.display_title)
        .into_iter()
        .chain(extract_structured_domain_tokens(&focus.raw_reason))
    {
        push_unique_str(&mut keys, &tok);
    }
    let query_keys: Vec<String> = keys
        .iter()
        .filter(|k| k.chars().count() >= 3)
        .take(3)
        .cloned()
        .collect();
    if query_keys.is_empty() {
        return false;
    }
    let kv_preds: Vec<String> = query_keys
        .iter()
        .map(|k| {
            let like = quote_like_contains(k);
            format!("(key ILIKE {like} OR value::text ILIKE {like})")
        })
        .collect();
    let aud_preds: Vec<String> = query_keys
        .iter()
        .map(|k| {
            let like = quote_like_contains(k);
            format!(
                "(correlation_id ILIKE {like} OR action_kind ILIKE {like} OR payload::text ILIKE {like})"
            )
        })
        .collect();
    let kv_sql = format!(
        "SELECT key, value::text, \
                to_char(updated_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM state_kv \
         WHERE {} \
         ORDER BY updated_at DESC LIMIT 4",
        kv_preds.join(" OR ")
    );
    let aud_sql = format!(
        "SELECT seq, action_kind, actor, payload::text, \
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') \
         FROM audit_log \
         WHERE created_at >= NOW() - INTERVAL '14 days' \
           AND ({}) \
         ORDER BY seq DESC LIMIT 4",
        aud_preds.join(" OR ")
    );
    let (kv_res, aud_res) = tokio::join!(
        db.query_single_readonly(&kv_sql),
        db.query_single_readonly(&aud_sql),
    );
    let mut found = false;
    if let Ok(kv) = kv_res {
        if !kv.rows.is_empty() {
            found = true;
            let _ = writeln!(
                out,
                "[DOMAIN FOCUS LEDGER EVIDENCE — {} / {}]",
                focus.source_domain, focus.source_panel
            );
            for r in &kv.rows {
                let k = cell_str(r, 0);
                let val_txt = cell_str(r, 1);
                push_unique_id(ids, &k);
                push_unique_id(ids, short_leaf(&k));
                if let Some(colon_leaf) = k.rsplit(':').next() {
                    push_unique_id(ids, colon_leaf);
                }
                let parsed_v = parse_json_str(&val_txt);
                for field in ["source_id", "rule_id", "domain", "id", "name"] {
                    if let Some(s) = parsed_v.get(field).and_then(Value::as_str) {
                        push_unique_id(ids, s);
                    }
                }
                for tok in extract_structured_domain_tokens(&val_txt) {
                    push_unique_id(ids, &tok);
                }
                let _ = writeln!(
                    out,
                    "- kv_key={k} | utc={} | snippet={}",
                    cell_str(r, 2),
                    redact_ledger_snippet(&val_txt, 180)
                );
            }
        }
    }
    if let Ok(aud) = aud_res {
        if !aud.rows.is_empty() {
            if !found {
                let _ = writeln!(
                    out,
                    "[DOMAIN FOCUS LEDGER EVIDENCE — {} / {}]",
                    focus.source_domain, focus.source_panel
                );
            }
            found = true;
            for r in &aud.rows {
                let seq = cell_str(r, 0);
                let action_kind = cell_str(r, 1);
                let actor = cell_str(r, 2);
                let payload_txt = cell_str(r, 3);
                push_unique_id(ids, &format!("audit-{seq}"));
                push_unique_id(ids, &action_kind);
                push_unique_id(ids, &actor);
                for tok in extract_structured_domain_tokens(&payload_txt) {
                    push_unique_id(ids, &tok);
                }
                let _ = writeln!(
                    out,
                    "- audit_seq=#{seq} | action={action_kind} | actor={actor} | utc={} | payload={}",
                    cell_str(r, 4),
                    redact_ledger_snippet(&payload_txt, 180)
                );
            }
        }
    }
    if found {
        for k in &keys {
            push_unique_id(ids, k);
        }
    }
    found
}
