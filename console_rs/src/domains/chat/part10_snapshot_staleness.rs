// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

//! Pure-Rust ontology snapshot staleness evaluator (`HOLE-09`).
//!
//! Computes elapsed age of the newest observed ontology timestamp and emits a localized
//! `[STALE_EVIDENCE_WARNING]` prompt contract header when age exceeds 15 minutes (900s).

/// Parse an ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SS...`) into Unix epoch seconds.
#[must_use]
pub(super) fn parse_iso_utc_to_unix_secs(iso: &str) -> Option<i64> {
    let s = iso.trim();
    if s.len() < 19 {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-'
        || b[7] != b'-'
        || (b[10] != b'T' && b[10] != b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: i64 = s.get(5..7)?.parse().ok()?;
    let day: i64 = s.get(8..10)?.parse().ok()?;
    let hour: i64 = s.get(11..13)?.parse().ok()?;
    let min: i64 = s.get(14..16)?.parse().ok()?;
    let sec: i64 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m_adj = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * m_adj + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let base_secs = days * 86_400 + hour * 3_600 + min * 60 + sec;
    let rest = s.get(19..).unwrap_or("");
    let tz_part = if let Some(after_dot) = rest.strip_prefix('.') {
        after_dot.trim_start_matches(|c: char| c.is_ascii_digit())
    } else {
        rest
    };
    let offset_secs = if let Some(sign) = tz_part.chars().next().filter(|&c| c == '+' || c == '-') {
        let digits = tz_part[1..].trim();
        let (oh, om): (i64, i64) = if digits.len() >= 5 && digits.as_bytes()[2] == b':' {
            (
                digits.get(0..2)?.parse().ok()?,
                digits.get(3..5)?.parse().ok()?,
            )
        } else if digits.len() >= 4 && digits.as_bytes()[0..4].iter().all(u8::is_ascii_digit) {
            (
                digits.get(0..2)?.parse().ok()?,
                digits.get(2..4)?.parse().ok()?,
            )
        } else {
            return None;
        };
        if oh > 23 || om > 59 {
            return None;
        }
        let mag = oh * 3_600 + om * 60;
        if sign == '+' {
            mag
        } else {
            -mag
        }
    } else {
        0
    };
    Some(base_secs - offset_secs)
}

/// Return `(age_minutes, freshness_status)` where `freshness_status` is `"fresh"`, `"stale"` (>15m),
/// or `"severe_stale"` (>=24h). Single source of truth shared across prompt headers, V-CLAIM V11, and evidence context.
#[must_use]
pub(super) fn compute_snapshot_age_and_status(
    newest_iso: &str,
    now_unix_secs: i64,
) -> Option<(i64, &'static str)> {
    const STALE_WARN_THRESHOLD_SECS: i64 = 15 * 60;
    const SEVERE_STALE_THRESHOLD_SECS: i64 = 24 * 3_600;
    let snap_secs = parse_iso_utc_to_unix_secs(newest_iso)?;
    let age_secs = now_unix_secs.saturating_sub(snap_secs);
    let age_mins = age_secs / 60;
    let status = if age_secs >= SEVERE_STALE_THRESHOLD_SECS {
        "severe_stale"
    } else if age_secs > STALE_WARN_THRESHOLD_SECS {
        "stale"
    } else {
        "fresh"
    };
    Some((age_mins, status))
}

/// Pick the more recent verified UTC timestamp between the newest mutated `Resource` row
/// (`newest_resource_iso`) and the latest healthy inventory observer / active snapshot timestamp
/// (`latest_snapshot_iso`). Stable Azure subscriptions with zero ARM deltas still refresh
/// `state_kv` on every healthy observer cycle, whereas an actually stopped/failing observer
/// lets both timestamps age past the staleness threshold.
#[must_use]
pub(crate) fn select_freshest_observation_iso<'a>(
    newest_resource_iso: &'a str,
    latest_snapshot_iso: &'a str,
) -> &'a str {
    let r = newest_resource_iso.trim();
    let s = latest_snapshot_iso.trim();
    match (
        parse_iso_utc_to_unix_secs(r),
        parse_iso_utc_to_unix_secs(s),
    ) {
        (Some(rs), Some(ss)) => {
            if ss >= rs {
                s
            } else {
                r
            }
        }
        (Some(_), None) => r,
        (None, Some(_)) => s,
        (None, None) => {
            if !r.is_empty() {
                r
            } else {
                s
            }
        }
    }
}

/// Format compact `(age_label, freshness_status)` for `Observation Freshness:` evidence lines.
#[must_use]
pub(super) fn format_freshness_age_fields(
    newest_iso: &str,
    fallback_iso: &str,
) -> (String, &'static str) {
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_i64, |d| d.as_secs() as i64);
    let target = select_freshest_observation_iso(newest_iso, fallback_iso);
    match compute_snapshot_age_and_status(target, now_s) {
        Some((mins, st)) => (format!("{mins}m"), st),
        None => (String::from("unknown"), "unknown"),
    }
}

/// Emit `[STALE_EVIDENCE_WARNING]` when the newest ontology snapshot is older than 15 minutes (900s).
#[must_use]
pub(super) fn compute_snapshot_staleness_warning(
    newest_iso: &str,
    now_unix_secs: i64,
    english: bool,
) -> Option<String> {
    let (age_mins, status) = compute_snapshot_age_and_status(newest_iso, now_unix_secs)?;
    if status == "fresh" {
        return None;
    }
    let severity = if status == "severe_stale" {
        if english {
            "SEVERE (>24h)"
        } else {
            "심각(24시간 초과)"
        }
    } else if english {
        "STALE (>15m)"
    } else {
        "지연(15분 초과)"
    };
    if english {
        Some(format!(
            "[STALE_EVIDENCE_WARNING: severity={severity} | snapshot_age_minutes={age_mins} | latest_observed_utc={newest_iso}]\n- Explicitly disclose that this ontology snapshot is {age_mins} minutes old rather than real-time live telemetry, and recommend triggering an inventory sync if fresh state is required."
        ))
    } else {
        Some(format!(
            "[STALE_EVIDENCE_WARNING: severity={severity} | snapshot_age_minutes={age_mins} | latest_observed_utc={newest_iso}]\n- 이 온톨로지 스냅샷은 현재 시각 대비 약 {age_mins}분 전 관측 데이터이므로 실시간 상태와 차이가 있을 수 있음을 명시하고, 최신 상태 확인이 필요하면 인벤토리 동기화를 권장하세요."
        ))
    }
}

/// Compute `(azure_connected_nodes, azure_isolated_nodes)` for active Azure ARM `Resource` nodes,
/// keeping them distinct from non-Resource ontology history/catalog nodes.
#[must_use]
pub(super) fn resolve_azure_connectivity_counts(ev: &crate::repos::chat::ChatDbEvidence) -> (i64, i64) {
    let az_conn = if ev.azure_connected_nodes > 0
        || ev.isolated_by_type.iter().any(|(t, _)| t == "Resource")
    {
        ev.azure_connected_nodes.min(ev.azure_resources_total)
    } else if ev.connected_nodes > 0 && ev.azure_resources_total > 0 {
        ev.connected_nodes.min(ev.azure_resources_total)
    } else {
        0
    };
    let az_iso = ev.azure_resources_total.saturating_sub(az_conn);
    (az_conn, az_iso)
}

/// Format compact non-Resource isolated object_type breakdown suffix for T0 replies and `/ontology`.
#[must_use]
pub(super) fn format_isolated_breakdown_suffix(
    isolated_by_type: &[(String, i64)],
    english: bool,
) -> String {
    if isolated_by_type.is_empty() {
        return String::new();
    }
    let parts = isolated_by_type
        .iter()
        .take(4)
        .map(|(ot, cnt)| {
            if english {
                format!("{ot} {cnt}")
            } else {
                format!("{ot} {cnt}건")
            }
        })
        .collect::<Vec<_>>()
        .join(" · ");
    if english {
        format!(" ({parts})")
    } else {
        format!(" — {parts}")
    }
}

pub(super) struct OntologyOverviewFallbackParts<'a> {
    pub(super) match_note: &'a str,
    pub(super) link_summary: &'a str,
    pub(super) incident_summary: &'a str,
    pub(super) latest_audit_sentence: &'a str,
    pub(super) resource_table: &'a str,
    pub(super) incident_table: &'a str,
}

/// Render the default ontology & operations overview fallback reply (`part8_db_grounded_reply`),
/// keeping active Azure ARM resource connectivity distinct from history/catalog isolated nodes.
#[must_use]
pub(super) fn format_ontology_overview_fallback(
    ev: &crate::repos::chat::ChatDbEvidence,
    is_en: bool,
    parts: &OntologyOverviewFallbackParts<'_>,
) -> String {
    let OntologyOverviewFallbackParts {
        match_note,
        link_summary,
        incident_summary,
        latest_audit_sentence,
        resource_table,
        incident_table,
    } = parts;
    let isolated_nodes = ev.resources_total.saturating_sub(ev.connected_nodes);
    let (azure_connected, azure_isolated) = resolve_azure_connectivity_counts(ev);
    let iso_detail = format_isolated_breakdown_suffix(&ev.isolated_by_type, is_en);
    if is_en {
        let loc_summary = ev
            .location_counts
            .iter()
            .take(6)
            .map(|(loc, cnt)| {
                format!(
                    "`{}`: {cnt}",
                    if loc.is_empty() {
                        "unspecified"
                    } else {
                        loc.as_str()
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(" · ");
        format!(
            "### Ontology & Operations Overview\n\n\
             Observed **{} total ontology nodes** (**{} connected**, **{} unlinked history/catalog nodes**{iso_detail}) with **{} Azure resources** (**{} connected**, **{} isolated**) and **{} links** (**{} broken**) [1][2].\n\n\
             - **Region distribution**: {loc_summary}\n\
             - **Governance & risk**: {} active rules · {} policy artifacts · {} incidents · {} pending approvals (HIL)\n\
             - **Audit ledger**: {} recorded entries (read-only boundary enforced; state changes require human approval in `/operations/hil-queue`) [3].",
            ev.resources_total,
            ev.connected_nodes,
            isolated_nodes,
            ev.azure_resources_total,
            azure_connected,
            azure_isolated,
            ev.links_total,
            ev.broken_links,
            ev.rules_total,
            ev.policies_total,
            ev.incidents_total,
            ev.hil_pending_total,
            ev.audits_total
        )
    } else {
        format!(
            "### 온톨로지 · 운영 현황 요약\n\n\
             {match_note} 결과, 전체 온톨로지 노드 **{}건**(연결 **{}개** · 이력/카탈로그 미연결 **{}개**{iso_detail}), Azure 실측 리소스 **{}건**(연결 **{}개** · 고립 **{}개**), 관계 링크 **{}건**(단절 링크 **{}건**)을 확인했습니다 [1].\n\n\
             - **온톨로지 계통**: {link_summary} [2]\n\
             - **정책 · 규칙**: 활성 규칙 {}개 · 정책 {}개 · 승인 대기 {}건\n\
             - **인시던트**: {}건: {incident_summary}\n\
             - **최근 감사 활동**: {latest_audit_sentence} (총 {}건) [3]{resource_table}{incident_table}",
            ev.resources_total,
            ev.connected_nodes,
            isolated_nodes,
            ev.azure_resources_total,
            azure_connected,
            azure_isolated,
            ev.links_total,
            ev.broken_links,
            ev.rules_total,
            ev.policies_total,
            ev.hil_pending_total,
            ev.incidents_total,
            ev.audits_total
        )
    }
}

/// Append a concise operator-facing freshness notice onto T0 deterministic DB replies (`W3-03`)
/// whenever the newest observed ontology snapshot is older than 15 minutes.
pub(super) fn append_stale_snapshot_banner_if_needed(
    body: &mut String,
    newest_iso: &str,
    fallback_iso: &str,
    english: bool,
) {
    if body.contains("지연된 온톨로지 스냅샷") || body.contains("stale ontology snapshot")
    {
        return;
    }
    let now_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0_i64, |d| d.as_secs() as i64);
    let target = select_freshest_observation_iso(newest_iso, fallback_iso);
    let Some((age_mins, status)) = compute_snapshot_age_and_status(target, now_s) else {
        return;
    };
    if status == "fresh" {
        return;
    }
    if english {
        body.push_str(&format!(
            "\n\n> Note: This summary uses a stale ontology snapshot (~{age_mins} minutes old); check live sync status in [Scope & Sync](/governance/scope)."
        ));
    } else {
        body.push_str(&format!(
            "\n\n> 안내: 이 요약은 지연된 온톨로지 스냅샷(약 {age_mins}분 전 관측)을 기준으로 작성되어 실시간 상태와 차이가 있을 수 있으며, 최신 확인을 위해 [인벤토리 · 동기화](/governance/scope)에서 실시간 동기화 상태를 확인하세요."
        ));
    }
}

/// Append high-relevance uploaded operational runbook / distilled causal RAG evidence onto
/// non-`governance_rag` T0 deterministic replies (`HOLE-R8`) so operational questions about an
/// Azure resource automatically surface matching uploaded SOPs even without saying "문서"/"SOP".
pub(super) fn append_strong_rag_evidence_if_needed(
    body: &mut String,
    topic: &str,
    rag_docs: &[crate::repos::chat::ChatKnowledgeDocRow],
    english: bool,
) {
    if matches!(topic, "governance_rag" | "sensitive_blocked" | "help") {
        return;
    }
    let strong: Vec<&crate::repos::chat::ChatKnowledgeDocRow> = rag_docs
        .iter()
        .filter(|d| {
            matches!(
                d.source_table.as_str(),
                "knowledge_chunk" | "document_version"
            ) && d.score >= 12
        })
        .take(2)
        .collect();
    if strong.is_empty() {
        return;
    }
    if english {
        body.push_str("\n\n#### Related Operational Runbooks & Distilled Causal Evidence\n");
    } else {
        body.push_str("\n\n#### 관련 운영 문서 · 증류 인과 근거\n");
    }
    for d in strong {
        let sec = if d.section.trim().is_empty() {
            String::new()
        } else {
            format!(" ({})", d.section.trim())
        };
        let snippet: String = d
            .excerpt
            .replace('\n', " ")
            .replace('|', "/")
            .chars()
            .take(160)
            .collect();
        body.push_str(&format!(
            "- **{}**{} (`{}`): {}\n",
            d.title, sec, d.doc_id, snippet
        ));
    }
}
