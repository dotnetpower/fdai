//! Live Monitor screen summary and unmeasured telemetry boundary module.
//! Handles panel header prefix stripping, live-monitor screen summaries, and
//! unmeasured telemetry separation so non-cost operational questions never
//! misroute to the FOCUS billing collector diagnostic template.

#[allow(unused_imports)]
use super::*;

/// Strip a leading bracketed screen header prefix such as
/// `[운영 · 실시간 모니터링] ...` so panel titles do not misfire lexical topic rules.
pub(super) fn strip_panel_header_prefix(prompt: &str) -> String {
    let trimmed = prompt.trim();
    if let Some(rest) = trimmed.strip_prefix('[') {
        if let Some(close_idx) = rest.find(']') {
            let after = rest[close_idx + 1..].trim();
            if !after.is_empty() {
                return after.to_string();
            }
        }
    }
    trimmed.to_string()
}

/// Detect whether the request is asking for a summary of the Operations Live
/// Monitor screen (`/operations/live`) via focus context, selected node, or header.
pub(super) fn is_live_monitor_screen_prompt(req: &ParsedStreamRequest, clean_prompt: &str) -> bool {
    let clean_lower = clean_prompt.to_ascii_lowercase();
    if clean_lower.starts_with('/') || is_quantity_or_count_prompt(clean_prompt) {
        return false;
    }
    let panel_is_live = req
        .focus_context
        .as_ref()
        .is_some_and(|fc| fc.source_panel.trim().eq_ignore_ascii_case("live"))
        || req.selected_node.trim().eq_ignore_ascii_case("live");
    let header_is_live = req.prompt.contains("[운영 · 실시간 모니터링]")
        || req.prompt.contains("실시간 모니터링")
        || req.context.contains("실시간 모니터링")
        || req.context.to_ascii_lowercase().contains("live monitor");
    if !(panel_is_live || header_is_live) {
        return false;
    }
    let has_other_explicit_domain = clean_prompt.contains("승인")
        || clean_lower.contains("approval")
        || clean_lower.contains("hil")
        || clean_prompt.contains("규칙")
        || clean_prompt.contains("정책")
        || clean_lower.contains("rule")
        || clean_prompt.contains("취약점")
        || clean_prompt.contains("코드 보안")
        || clean_lower.contains("cve-")
        || clean_prompt.contains("권한")
        || clean_lower.contains("rbac")
        || clean_prompt.contains("런북")
        || clean_prompt.contains("거버넌스 문서")
        || clean_prompt.contains("계통")
        || clean_prompt.contains("온톨로지");
    let explicit_screen_ask = clean_prompt.contains("현재 화면")
        || clean_prompt.contains("관측 소스")
        || clean_prompt.contains("수집기")
        || clean_prompt.contains("신선도")
        || clean_lower.contains("current screen")
        || clean_lower.contains("observer source")
        || clean_lower.contains("collector");
    if explicit_screen_ask {
        return true;
    }
    if has_other_explicit_domain {
        return false;
    }
    clean_prompt.contains("이상 징후")
        || clean_prompt.contains("우선 확인")
        || clean_prompt.contains("요약")
        || clean_lower.contains("anomal")
        || clean_lower.contains("summary")
}

/// Detect non-billing real-time telemetry metric queries (latency, p99, CPU/memory
/// utilization, QPS, 5xx, packet drops, etc.) that are not ingested in the ontology
/// snapshot — explicitly excluding bare "실시간" so screen titles never misfire.
pub(super) fn is_unmeasured_telemetry_prompt(clean_prompt: &str) -> bool {
    let lower = clean_prompt.to_ascii_lowercase();
    clean_prompt.contains("대역폭")
        || clean_prompt.contains("커넥션 풀")
        || clean_prompt.contains("이그레스")
        || clean_prompt.contains("가용률")
        || clean_prompt.contains("에러율")
        || clean_prompt.contains("복제 지연")
        || clean_prompt.contains("사용률")
        || clean_prompt.contains("저장 용량")
        || clean_prompt.contains("데이터 용량")
        || clean_prompt.contains("잔여 용량")
        || clean_prompt.contains("패킷 드롭")
        || clean_prompt.contains("스로틀링")
        || clean_prompt.contains("타임아웃")
        || clean_prompt.contains("왕복 지연")
        || clean_prompt.contains("오토스케일")
        || lower.contains("egress")
        || lower.contains("iops")
        || lower.contains("mbps")
        || lower.contains("bandwidth")
        || lower.contains("qps")
        || lower.contains("connection count")
        || lower.contains("latency")
        || lower.contains("p99")
        || lower.contains("p50")
        || lower.contains("response time")
        || lower.contains("sla")
        || lower.contains("5xx")
        || lower.contains("vram")
        || lower.contains("free disk")
        || lower.contains("disk space")
        || lower.contains("packet drop")
        || lower.contains("retransmission")
        || lower.contains("query execution duration")
        || lower.contains("query duration")
        || lower.contains("container restarts")
        || lower.contains("pod restart")
        || lower.contains("timeout")
        || lower.contains("requests per second")
        || lower.contains("pull latency")
        || lower.contains("throttl")
        || lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| matches!(w, "rps" | "rtt" | "tps"))
        || lower.contains("memory utilization")
        || lower.contains("cpu utilization")
        || lower.contains("replication lag")
}

/// Concise trajectory lookup summary for live_monitor and telemetry_unavailable topics.
pub(super) fn live_monitor_bucket_lookup_summary(topic_tag: &str, ev: &ChatDbEvidence) -> String {
    match topic_tag {
        "live_monitor" => format!(
            "실시간 모니터링 원장 조회: 인시던트 {}건 · 승인 대기 {}건 · 감사 {}건",
            ev.incidents_total, ev.hil_pending_total, ev.audits_total
        ),
        "telemetry_unavailable" => format!(
            "실시간 텔레메트리 미수집 경계 확인: Azure 리소스 {}건 실측 기준",
            ev.azure_resources_total
        ),
        _ => format!(
            "지표·비용 수집 진단: FOCUS 비용 수집기 {}건 (미측정 경계 유지)",
            ev.focus_cost_export_count
        ),
    }
}

#[derive(Debug, Default)]
struct ObserverLedgerStats {
    healthy: usize,
    stale_count: usize,
    degraded_count: usize,
    total: usize,
    stale_or_degraded_sources: Vec<String>,
}

/// Sources older than 60 minutes are treated as stale/expired so Live Monitor
/// summaries never contradict the UI freshness badges (`만료/지연`).
const OBSERVER_SOURCE_STALE_SECS: i64 = 3600;

fn parse_observer_ledger_stats(
    focus_ev: Option<&crate::repos::chat_focus_resolver::FocusLedgerEvidence>,
) -> Option<ObserverLedgerStats> {
    let blk = focus_ev
        .filter(|fe| fe.ledger_found && !fe.evidence_block.is_empty())
        .map(|fe| fe.evidence_block.as_str())?;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut stats = ObserverLedgerStats::default();
    let mut header_healthy = 0usize;
    let mut header_total = 0usize;
    let mut parsed_rows = 0usize;

    for line in blk.lines() {
        let trimmed = line.trim();
        if let Some(pos) = trimmed.find("healthy_sources=") {
            let tail = &trimmed[pos + "healthy_sources=".len()..];
            let token = tail.split_whitespace().next().unwrap_or("");
            if let Some((h_s, t_s)) = token.split_once('/') {
                if let (Ok(h), Ok(t)) = (h_s.parse::<usize>(), t_s.parse::<usize>()) {
                    header_healthy = h;
                    header_total = t;
                }
            }
        } else if trimmed.starts_with("* source=") {
            parsed_rows += 1;
            let src_name = trimmed
                .trim_start_matches("* source=")
                .split('|')
                .next()
                .unwrap_or("")
                .trim();
            let status_ok = trimmed.contains("status=healthy")
                || trimmed.contains("status=ready")
                || (trimmed.contains("status=completed") && trimmed.contains("coverage=ready"));
            let updated_iso = trimmed
                .split("updated_utc=")
                .nth(1)
                .and_then(|s| s.split('|').next())
                .map(str::trim)
                .unwrap_or("");
            let is_stale = parse_iso_utc_to_unix_secs(updated_iso)
                .map(|ts| now_secs > ts && now_secs.saturating_sub(ts) > OBSERVER_SOURCE_STALE_SECS)
                .unwrap_or(false);
            if !status_ok {
                stats.degraded_count += 1;
                if !src_name.is_empty() && stats.stale_or_degraded_sources.len() < 5 {
                    stats.stale_or_degraded_sources.push(src_name.to_string());
                }
            } else if is_stale {
                stats.stale_count += 1;
                if !src_name.is_empty() && stats.stale_or_degraded_sources.len() < 5 {
                    stats.stale_or_degraded_sources.push(src_name.to_string());
                }
            } else {
                stats.healthy += 1;
            }
        }
    }

    if parsed_rows > 0 {
        stats.total = parsed_rows.max(header_total);
        // If header reports more sources than listed lines, keep conservative count
        let accounted = stats.healthy + stats.stale_count + stats.degraded_count;
        if stats.total > accounted {
            stats.stale_count += stats.total - accounted;
        }
        Some(stats)
    } else if header_total > 0 {
        stats.healthy = header_healthy;
        stats.total = header_total;
        stats.degraded_count = header_total.saturating_sub(header_healthy);
        Some(stats)
    } else {
        None
    }
}

/// Build an operational Live Monitor (`/operations/live`) summary grounded in
/// observer source health ledgers, active incidents, HIL pending approvals,
/// resource state anomalies, and recent audit activity.
pub(super) fn build_live_monitor_summary_reply(
    _req: &ParsedStreamRequest,
    ev: &ChatDbEvidence,
    focus_ev: Option<&crate::repos::chat_focus_resolver::FocusLedgerEvidence>,
    is_en: bool,
    latest_audit_kst: &str,
    incident_summary: &str,
) -> String {
    let obs_stats = parse_observer_ledger_stats(focus_ev);
    let active_inc_count = ev
        .incidents
        .iter()
        .filter(|i| {
            !i.state.eq_ignore_ascii_case("resolved") && !i.state.eq_ignore_ascii_case("closed")
        })
        .count();

    if is_en {
        let obs_line = match &obs_stats {
            Some(st) => {
                let degraded = st.total.saturating_sub(st.healthy);
                let sample = if st.stale_or_degraded_sources.is_empty() {
                    String::new()
                } else {
                    format!(" (affected: `{}`)", st.stale_or_degraded_sources.join("`, `"))
                };
                format!(
                    "- **Observer Source Health**: **{}/{} healthy** · **{} stale/degraded**{sample} [1]",
                    st.healthy, st.total, degraded
                )
            }
            None => format!(
                "- **Observed Inventory Scope**: **{} Azure resources** ({} ontology entities · {} links · latest update `{}`) [1]",
                ev.azure_resources_total,
                ev.resources_total,
                ev.links_total,
                if ev.newest_resource_updated_at.is_empty() {
                    "unmeasured"
                } else {
                    ev.newest_resource_updated_at.as_str()
                }
            ),
        };
        format!(
            "### Operations · Live Monitor Summary\n\n\
             Based on live local PostgreSQL operational ledgers (read-only boundary):\n\n\
             {obs_line}\n\
             - **Active Incidents & Resource Anomalies**: **{} active** (of {} total: {incident_summary}) · **{} failed** · **{} stopped/deallocated** resources [2]\n\
             - **Pending Human Approvals (HIL)**: **{} pending** item(s) awaiting review in `/operations/hil-queue` [2]\n\
             - **Control Loop & Audit Activity**: **{} recorded entries** (last 24h: {} · latest: `{latest_audit_kst}`) [3]\n\n\
             **Recommended Next Checks**\n\
             1. Verify collector / observation-campaign freshness and trigger an inventory sync if sources are stale (`/operations/live`).\n\
             2. Triage open incidents (`/operations/incidents`) and review pending HIL approvals (`/operations/hil-queue`) before any state change.",
            active_inc_count,
            ev.incidents_total,
            ev.failed_resources_total,
            ev.stopped_or_deallocated_total,
            ev.hil_pending_total,
            ev.audits_total,
            ev.audits_24h,
        )
    } else {
        let obs_line = match &obs_stats {
            Some(st) => {
                let degraded = st.total.saturating_sub(st.healthy);
                let sample = if st.stale_or_degraded_sources.is_empty() {
                    String::new()
                } else {
                    format!(" (주요 대상: `{}`)", st.stale_or_degraded_sources.join("`, `"))
                };
                format!(
                    "- **관측 소스 헬스**: 전체 **{}개 중 정상 {}개 · 만료/주의 {}개**{sample} [1]",
                    st.total, st.healthy, degraded
                )
            }
            None => format!(
                "- **관측 리소스 범위**: Azure 실측 **{}건** (온톨로지 엔티티 **{}건** · 관계 **{}건**) [1]",
                ev.azure_resources_total, ev.resources_total, ev.links_total
            ),
        };
        format!(
            "### 운영 · 실시간 모니터링 핵심 요약\n\n\
             현재 로컬 PostgreSQL 실측 원장 기준(조회 전용) 핵심 이상 징후와 우선 확인 사항입니다:\n\n\
             {obs_line}\n\
             - **이상 징후 · 리소스 상태**: 활성 인시던트 **{}건**(전체 {}건: {incident_summary}) · 장애(Failed) 리소스 **{}건** · 중지/할당 해제 **{}건** [2]\n\
             - **승인 대기열(HIL)**: 검토 대기 **{}건** (`/operations/hil-queue`에서 7대 안전장치 확인 후 처리) [2]\n\
             - **최근 제어 루프 · 운영 이력**: 누적 **{}건** (최근 24시간 **{}건** · 최신 기록: {latest_audit_kst}) [3]\n\n\
             **우선 확인 조치**\n\
             1. 만료/지연된 관측 소스 수집기 상태를 점검하고 필요 시 인벤토리·관측 동기화를 재개하세요 (`/operations/live`).\n\
             2. 진행 중인 인시던트(`/operations/incidents`)와 승인 대기 항목(`/operations/hil-queue`)의 우선순위를 확인하세요.",
            active_inc_count,
            ev.incidents_total,
            ev.failed_resources_total,
            ev.stopped_or_deallocated_total,
            ev.hil_pending_total,
            ev.audits_total,
            ev.audits_24h,
        )
    }
}

/// Build an honest diagnostic reply when a user asks for real-time performance
/// telemetry (latency, p99, CPU/memory %, 5xx, QPS, etc.) that is not stored in
/// the ontology snapshot — without misrouting to FOCUS billing collectors.
pub(super) fn build_telemetry_unavailable_reply(
    ev: &ChatDbEvidence,
    is_en: bool,
    latest_audit_kst: &str,
) -> String {
    if is_en {
        format!(
            "### Real-Time Telemetry Boundary (Unmeasured)\n\n\
             Live performance telemetry (such as CPU/memory utilization, HTTP latency/p99, 5xx rate, QPS, or network throughput) is **not ingested** in the current ontology snapshot and is **never substituted with `0`** [1].\n\n\
             - **Observed Azure resources**: {} ({} ontology entities · {} links) [2]\n\
             - **State anomalies**: {} failed · {} stopped/deallocated · {} incidents\n\
             - **Audit ledger**: {} entries (latest: `{latest_audit_kst}`)\n\n\
             Check observer source freshness in `/operations/live` or Azure Monitor metrics directly for live time-series values.",
            ev.azure_resources_total,
            ev.resources_total,
            ev.links_total,
            ev.failed_resources_total,
            ev.stopped_or_deallocated_total,
            ev.incidents_total,
            ev.audits_total,
        )
    } else {
        format!(
            "### 실시간 텔레메트리 미수집 경계 안내\n\n\
             요청하신 실시간 성능·트래픽 지표(CPU·메모리 사용률, 응답 지연 p99, 5xx 에러율, 대역폭, QPS/IOPS 등)는 현재 온톨로지 스냅샷에 **수집되지 않은 미측정 항목**이며, **0으로 대체해 추정하지 않습니다** [1].\n\n\
             - **관측된 Azure 리소스**: {}건 (전체 온톨로지 {}건 · 관계 {}건) [2]\n\
             - **상태 이상 · 인시던트**: 장애 {}건 · 중지/할당 해제 {}건 · 인시던트 {}건\n\
             - **최근 운영 이력**: 누적 {}건 (최신 기록: {latest_audit_kst})\n\n\
             실시간 시계열 수치는 `/operations/live`의 관측 소스 신선도 점검 또는 Azure Monitor 메트릭에서 직접 확인해 주세요.",
            ev.azure_resources_total,
            ev.resources_total,
            ev.links_total,
            ev.failed_resources_total,
            ev.stopped_or_deallocated_total,
            ev.incidents_total,
            ev.audits_total,
        )
    }
}
