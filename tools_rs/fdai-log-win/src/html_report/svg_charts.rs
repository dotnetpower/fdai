//! Pure-Rust inline SVG visualizers for the standalone editorial HTML report:
//! 1. Semi-circular composite risk score dial (`0..100`)
//! 2. Ontology causal attack-pattern & entity relationship diagram
//! 3. 8-stage MITRE ATT&CK kill-chain progression heatmap
//! 4. Daily log volume & alert severity bar chart
#![forbid(unsafe_code)]
#![deny(clippy::all)]

use std::collections::BTreeMap;

use fdai_contracts::xlsx_workbook::WorkbookLocale;

use crate::model::{DailyBucket, OnPremAnalysisReport, Severity};
use crate::ontology_inference::{OntologyEdge, OntologyNode, OntologyNodeKind};
use crate::xlsx_report::Masker;

/// Strictly escape text interpolated into SVG/HTML attributes and nodes (XSS-proof).
#[must_use]
pub(crate) fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn mask_node_label(node: &OntologyNode, masker: &Masker) -> String {
    match node.mask_kind.as_str() {
        "IP" => masker.mask_ip(&node.raw_token),
        "USER" => masker.mask_account(&node.raw_token),
        "HOST" => masker.mask_host(&node.raw_token),
        _ => node.label.clone(),
    }
}

/// Render a refined semi-circular risk score dial (`0..100`).
#[must_use]
pub(crate) fn render_risk_gauge_svg(score: u32, loc: WorkbookLocale) -> String {
    let clamped = score.min(100);
    let (stroke, band_ko, band_en) = if clamped >= 80 {
        ("#b91c1c", "긴급 침해 위험", "Critical Risk")
    } else if clamped >= 50 {
        ("#c2410c", "고위험 검증 필요", "High Risk")
    } else if clamped >= 20 {
        ("#a16207", "주의 · 외부 시도", "Watch / Probes")
    } else {
        ("#15803d", "양호 · 정상 범위", "Low / Clean")
    };
    let band = loc.pick(band_en, band_ko);
    const ARC_LEN: f64 = 232.48;
    let filled = (ARC_LEN * (clamped as f64 / 100.0)).clamp(0.0, ARC_LEN);
    format!(
        r##"<svg viewBox="0 0 200 124" width="200" height="124" role="img" aria-label="Risk Score {clamped} out of 100">
  <path d="M 26 102 A 74 74 0 0 1 174 102" fill="none" stroke="#e6e2d8" stroke-width="14" stroke-linecap="round"/>
  <path d="M 26 102 A 74 74 0 0 1 174 102" fill="none" stroke="{stroke}" stroke-width="14" stroke-linecap="round"
        stroke-dasharray="{filled:.1} {ARC_LEN:.1}"/>
  <text x="100" y="84" text-anchor="middle" font-family="Georgia, serif" font-size="34" font-weight="700" fill="#18181b">{clamped}</text>
  <text x="100" y="102" text-anchor="middle" font-size="11" font-weight="600" fill="{stroke}">{band}</text>
  <text x="26" y="119" text-anchor="middle" font-size="10" fill="#71717a">0</text>
  <text x="174" y="119" text-anchor="middle" font-size="10" fill="#71717a">100</text>
</svg>"##
    )
}

/// Render layered left-to-right Ontology Causal Attack Pattern Graph as inline SVG.
#[must_use]
pub(crate) fn render_ontology_graph_svg(
    nodes: &[OntologyNode],
    edges: &[OntologyEdge],
    masker: &Masker,
    loc: WorkbookLocale,
) -> String {
    if nodes.is_empty() {
        return format!(
            r##"<svg viewBox="0 0 960 120" width="960" height="120" role="img">
  <rect x="8" y="8" width="944" height="104" rx="10" fill="#f5f3ee" stroke="#e6e2d8"/>
  <text x="480" y="64" text-anchor="middle" font-size="14" fill="#52525b">{}</text>
</svg>"##,
            escape_xml(loc.pick(
                "No intrusion entities observed — analyzed logs are clean.",
                "공격 연관 엔티티가 관측되지 않았습니다 — 분석 범위가 정상 상태입니다."
            ))
        );
    }

    let mut columns: [Vec<&OntologyNode>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for node in nodes {
        let col = node.kind.layer_index().min(3);
        if columns[col].len() < 6 {
            columns[col].push(node);
        }
    }

    let active_cols: Vec<usize> = (0..4).filter(|&c| !columns[c].is_empty()).collect();
    let col_count = active_cols.len().max(1);
    let max_rows = active_cols
        .iter()
        .map(|&c| columns[c].len())
        .max()
        .unwrap_or(1);

    let svg_w: i32 = 1040;
    let node_w: i32 = 204;
    let node_h: i32 = 54;
    let row_gap: i32 = 18;
    let top_pad: i32 = 54;
    let bottom_pad: i32 = 46;
    let content_h = (max_rows as i32) * node_h + ((max_rows.saturating_sub(1)) as i32) * row_gap;
    let svg_h = (top_pad + content_h + bottom_pad).max(190);

    let col_headers_ko = [
        "1. 출발지 / 외부 행위자",
        "2. 접근 경로 / 계정",
        "3. 대상 서버 / 핵심 자산",
        "4. 영향 / 방어 회피",
    ];
    let col_headers_en = [
        "1. Source / Actor",
        "2. Entry Surface / Identity",
        "3. Target Server / Asset",
        "4. Impact / Evasion",
    ];

    let mut pos: BTreeMap<&str, (i32, i32)> = BTreeMap::new();
    let mut svg = format!(
        r##"<svg viewBox="0 0 {svg_w} {svg_h}" width="{svg_w}" height="{svg_h}" role="img" aria-label="Ontology Attack Graph">
  <defs>
    <marker id="arr-crit" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
      <path d="M 0 1 L 10 5 L 0 9 z" fill="#b91c1c"/>
    </marker>
    <marker id="arr-high" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
      <path d="M 0 1 L 10 5 L 0 9 z" fill="#c2410c"/>
    </marker>
    <marker id="arr-med" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
      <path d="M 0 1 L 10 5 L 0 9 z" fill="#a16207"/>
    </marker>
    <marker id="arr-muted" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
      <path d="M 0 1 L 10 5 L 0 9 z" fill="#94a3b8"/>
    </marker>
  </defs>
  <rect x="0" y="0" width="{svg_w}" height="{svg_h}" rx="12" fill="#faf9f6" stroke="#e6e2d8"/>
"##
    );

    let left_margin = 24;
    let usable_w = svg_w - left_margin * 2 - node_w;
    for (slot_idx, &col_idx) in active_cols.iter().enumerate() {
        let x = if col_count == 1 {
            (svg_w - node_w) / 2
        } else {
            left_margin + (usable_w * (slot_idx as i32)) / ((col_count - 1) as i32)
        };
        let header = loc.pick(col_headers_en[col_idx], col_headers_ko[col_idx]);
        svg.push_str(&format!(
            r##"  <text x="{}" y="30" text-anchor="middle" font-size="11.5" font-weight="700" fill="#52525b">{}</text>
"##,
            x + node_w / 2,
            escape_xml(header)
        ));

        let col_nodes = &columns[col_idx];
        let col_h = (col_nodes.len() as i32) * node_h
            + (col_nodes.len().saturating_sub(1) as i32) * row_gap;
        let start_y = top_pad + (content_h - col_h) / 2;
        for (r_idx, node) in col_nodes.iter().enumerate() {
            let y = start_y + (r_idx as i32) * (node_h + row_gap);
            pos.insert(node.id.as_str(), (x, y));
        }
    }

    for (edge_idx, edge) in edges.iter().enumerate() {
        let (Some(&(x1, y1)), Some(&(x2, y2))) =
            (pos.get(edge.from_id.as_str()), pos.get(edge.to_id.as_str()))
        else {
            continue;
        };
        let sx = if x2 >= x1 { x1 + node_w } else { x1 };
        let ex = if x2 >= x1 { x2 } else { x2 + node_w };
        let sy = y1 + node_h / 2;
        let ey = y2 + node_h / 2;
        let cx = (sx + ex) / 2;
        let is_blocked = edge.relation == "PROBED_BLOCKED" || edge.relation == "OPERATIONAL";
        let (stroke, dash, marker) = if is_blocked {
            ("#94a3b8", " stroke-dasharray=\"5,4\"", "url(#arr-muted)")
        } else if edge.severity == Severity::Critical
            || edge.relation == "IMPAIRED_LOG"
            || edge.relation == "IMPACT"
        {
            ("#b91c1c", "", "url(#arr-crit)")
        } else if edge.severity == Severity::High {
            ("#c2410c", "", "url(#arr-high)")
        } else {
            ("#a16207", "", "url(#arr-med)")
        };
        let stroke_w = if edge.effect_verified { "2.2" } else { "1.6" };
        svg.push_str(&format!(
            r##"  <path d="M {sx} {sy} C {cx} {sy}, {cx} {ey}, {ex} {ey}" fill="none" stroke="{stroke}" stroke-width="{stroke_w}"{dash} marker-end="{marker}" opacity="0.9"/>
"##
        ));
        let lbl = loc.pick(&edge.label_en, &edge.label_ko);
        let stagger = ((edge_idx % 3) as i32 - 1) * 8;
        let mx = (sx + ex) / 2;
        let my = (sy + ey) / 2 - 4 + stagger;
        let tag = format!("{} ({}x)", lbl, edge.hit_count);
        let pill_w = ((tag.chars().count() as i32) * 7 + 16).clamp(64, 152);
        svg.push_str(&format!(
            r##"  <rect x="{}" y="{}" width="{pill_w}" height="16" rx="4" fill="#faf9f6" fill-opacity="0.92" stroke="#e6e2d8" stroke-width="0.7"/>
  <text x="{mx}" y="{my}" text-anchor="middle" font-size="9.5" font-weight="600" fill="{stroke}">{}</text>
"##,
            mx - pill_w / 2,
            my - 11,
            escape_xml(&tag)
        ));
    }

    for &col_idx in &active_cols {
        for node in &columns[col_idx] {
            let Some(&(x, y)) = pos.get(node.id.as_str()) else { continue };
            let (fill, border, dot_col) = if node.risk_score >= 80 {
                ("#fef2f2", "#fecaca", "#b91c1c")
            } else if node.risk_score >= 50 {
                ("#fff7ed", "#fed7aa", "#c2410c")
            } else if node.risk_score >= 20 {
                ("#fefce8", "#fde68a", "#a16207")
            } else {
                ("#f0fdf4", "#bbf7d0", "#15803d")
            };
            let kind_tag = match node.kind {
                OntologyNodeKind::ExternalActor => loc.pick("EXTERNAL IP", "외부 IP"),
                OntologyNodeKind::InternalClient => loc.pick("INTERNAL IP", "내부 IP"),
                OntologyNodeKind::Identity => loc.pick("ACCOUNT", "계정"),
                OntologyNodeKind::WebSurface => loc.pick("WEB URI", "웹 경로"),
                OntologyNodeKind::DomainController => loc.pick("AD DC", "AD DC"),
                OntologyNodeKind::ExchangeServer => loc.pick("EXCHANGE", "Exchange"),
                OntologyNodeKind::ServerAsset => loc.pick("SERVER", "서버"),
                OntologyNodeKind::ImpactOrEvasion => loc.pick("IMPACT", "침해 영향"),
            };
            let masked_lbl = mask_node_label(node, masker);
            let title = truncate_label(&masked_lbl, 24);
            let sub = format!("{kind_tag} · {}x · risk {}", node.hit_count, node.risk_score);
            svg.push_str(&format!(
                r##"  <g>
    <rect x="{x}" y="{y}" width="{node_w}" height="{node_h}" rx="9" fill="{fill}" stroke="{border}" stroke-width="1.2"/>
    <circle cx="{}" cy="{}" r="4" fill="{dot_col}"/>
    <text x="{}" y="{}" font-family="Consolas, monospace" font-size="11.5" font-weight="700" fill="#18181b">{}</text>
    <text x="{}" y="{}" font-size="10" fill="#52525b">{}</text>
  </g>
"##,
                x + 14,
                y + 20,
                x + 24,
                y + 24,
                escape_xml(&title),
                x + 14,
                y + 42,
                escape_xml(&sub)
            ));
        }
    }

    let ly = svg_h - 16;
    let legend_crit = loc.pick("Verified Exploit / Critical", "실행/침투 확인 (긴급)");
    let legend_high = loc.pick("Suspected / Lateral", "의심 / 횡적이동");
    let legend_blk = loc.pick("Deflected Probe (3xx/4xx)", "차단/리다이렉트 시도 (무영향)");
    svg.push_str(&format!(
        r##"  <line x1="28" y1="{ly}" x2="54" y2="{ly}" stroke="#b91c1c" stroke-width="2.2"/>
  <text x="60" y="{}" font-size="10.5" fill="#52525b">{}</text>
  <line x1="230" y1="{ly}" x2="256" y2="{ly}" stroke="#c2410c" stroke-width="1.8"/>
  <text x="262" y="{}" font-size="10.5" fill="#52525b">{}</text>
  <line x1="420" y1="{ly}" x2="446" y2="{ly}" stroke="#94a3b8" stroke-width="1.8" stroke-dasharray="5,4"/>
  <text x="452" y="{}" font-size="10.5" fill="#52525b">{}</text>
</svg>"##,
        ly + 4,
        escape_xml(legend_crit),
        ly + 4,
        escape_xml(legend_high),
        ly + 4,
        escape_xml(legend_blk)
    ));
    svg
}

/// Render 8-stage MITRE ATT&CK Kill-Chain progression heatmap strip as inline SVG.
#[must_use]
pub(crate) fn render_killchain_heatmap_svg(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> String {
    let stages = &report.ontology_inference.stage_metrics;
    if stages.is_empty() {
        return String::new();
    }
    let w = 1040;
    let h = 112;
    let gap = 8;
    let pad = 12;
    let count = stages.len() as i32;
    let cell_w = (w - pad * 2 - gap * (count - 1)) / count;

    let mut svg = format!(
        r##"<svg viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="Kill-Chain Stage Heatmap">
"##
    );
    for (idx, st) in stages.iter().enumerate() {
        let x = pad + (idx as i32) * (cell_w + gap);
        let (bg, border, num_col) = if st.confirmed_count > 0 {
            match st.max_severity {
                Some(Severity::Critical) => ("#fef2f2", "#f87171", "#b91c1c"),
                Some(Severity::High) => ("#fff7ed", "#fb923c", "#c2410c"),
                _ => ("#fefce8", "#facc15", "#a16207"),
            }
        } else if st.hit_count > 0 {
            ("#fefce8", "#fde68a", "#a16207")
        } else {
            ("#f5f3ee", "#e6e2d8", "#a1a1aa")
        };
        let label = loc.pick(&st.label_en, &st.label_ko);
        let sub = if st.hit_count == 0 {
            loc.pick("Clean", "미탐지").to_string()
        } else if st.confirmed_count == 0 {
            format!("{} ({})", st.hit_count, loc.pick("deflected", "차단"))
        } else {
            format!("{} ({} {})", st.hit_count, st.confirmed_count, loc.pick("active", "유효"))
        };
        svg.push_str(&format!(
            r##"  <g>
    <rect x="{x}" y="8" width="{cell_w}" height="94" rx="10" fill="{bg}" stroke="{border}" stroke-width="1.2"/>
    <text x="{}" y="28" text-anchor="middle" font-size="10.5" font-weight="700" fill="#52525b">{}</text>
    <text x="{}" y="63" text-anchor="middle" font-family="Georgia, serif" font-size="24" font-weight="700" fill="{num_col}">{}</text>
    <text x="{}" y="86" text-anchor="middle" font-size="10" fill="#71717a">{}</text>
  </g>
"##,
            x + cell_w / 2,
            escape_xml(label),
            x + cell_w / 2,
            st.hit_count,
            x + cell_w / 2,
            escape_xml(&sub)
        ));
    }
    svg.push_str("</svg>");
    svg
}

/// Render a clean daily alert/event trend bar chart when daily buckets exist.
#[must_use]
pub(crate) fn render_daily_trend_svg(daily: &[DailyBucket], loc: WorkbookLocale) -> String {
    let valid: Vec<&DailyBucket> = daily.iter().filter(|d| d.date_utc != "unknown").collect();
    if valid.is_empty() {
        return String::new();
    }
    let slice = if valid.len() > 21 {
        &valid[valid.len() - 21..]
    } else {
        &valid[..]
    };
    let max_ev = slice.iter().map(|d| d.total_events).max().unwrap_or(1).max(1);
    let w = 1040;
    let h = 156;
    let pad_l = 42;
    let pad_r = 18;
    let chart_w = w - pad_l - pad_r;
    let bar_slot = (chart_w / (slice.len() as i32).max(1)).max(16);
    let bar_w = (bar_slot - 10).clamp(8, 36);

    let mut svg = format!(
        r##"<svg viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="Daily Log Volume & Alerts">
  <line x1="{pad_l}" y1="122" x2="{}" y2="122" stroke="#d4cfc3" stroke-width="1"/>
"##,
        w - pad_r
    );
    for (idx, b) in slice.iter().enumerate() {
        let cx = pad_l + (idx as i32) * bar_slot + bar_slot / 2;
        let ev_h = (((b.total_events as f64) / (max_ev as f64)) * 88.0).round().max(4.0) as i32;
        let y = 122 - ev_h;
        let alert_sum = b.critical_findings + b.high_findings + b.medium_findings;
        let fill = if b.critical_findings > 0 {
            "#b91c1c"
        } else if b.high_findings > 0 {
            "#c2410c"
        } else if b.medium_findings > 0 {
            "#d97706"
        } else {
            "#94a3b8"
        };
        let date_short = if b.date_utc.len() >= 10 {
            &b.date_utc[5..10]
        } else {
            &b.date_utc
        };
        svg.push_str(&format!(
            r##"  <rect x="{}" y="{y}" width="{bar_w}" height="{ev_h}" rx="4" fill="{fill}" opacity="0.86">
    <title>{}: {} events / {} alerts</title>
  </rect>
  <text x="{cx}" y="{}" text-anchor="middle" font-family="Consolas, monospace" font-size="9.5" fill="#52525b">{}</text>
  <text x="{cx}" y="138" text-anchor="middle" font-family="Consolas, monospace" font-size="9.5" fill="#71717a">{}</text>
"##,
            cx - bar_w / 2,
            escape_xml(&b.date_utc),
            b.total_events,
            alert_sum,
            y - 4,
            if alert_sum > 0 {
                format!("{alert_sum}!")
            } else {
                String::new()
            },
            escape_xml(date_short)
        ));
    }
    svg.push_str(&format!(
        r##"  <text x="{pad_l}" y="16" font-size="11" fill="#71717a">{}</text>
</svg>"##,
        escape_xml(loc.pick(
            "Daily Log Volume (bars colored by highest finding severity)",
            "일자별 로그 추이 (막대 색상 = 해당 일자 최고 경보 심각도, 숫자 = 경보 건수)"
        ))
    ));
    svg
}

/// Render an editorial Alert-Compression Funnel & Risk Driver Decomposition inline SVG.
#[must_use]
pub(crate) fn render_alert_compression_svg(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> String {
    let onto = &report.ontology_inference;
    let w = 1040;
    let h = 192;
    let raw = onto.raw_alerts_evaluated.max(1);
    let max_bar_w = 290.0_f64;

    let rows: [(&str, &str, u64, &str); 4] = [
        ("원본 규칙 경보", "Raw Rule Alerts", onto.raw_alerts_evaluated, "#64748b"),
        ("오탐 · 차단 · 노이즈 반증", "FP / Deflected Refuted", onto.fp_refuted_alerts, "#a16207"),
        (
            "침해 의심 에피소드",
            "Suspected Episodes",
            onto.suspected_compromise_episodes as u64,
            "#c2410c",
        ),
        (
            "확정 침해 에피소드 (P0)",
            "Confirmed Intrusion (P0)",
            onto.confirmed_intrusion_episodes as u64,
            "#b91c1c",
        ),
    ];

    let mut svg = format!(
        r##"<svg viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="Ontology Alert Compression and Risk Drivers">
  <rect x="0" y="0" width="510" height="{h}" rx="12" fill="#faf9f6" stroke="#e6e2d8"/>
  <rect x="530" y="0" width="510" height="{h}" rx="12" fill="#faf9f6" stroke="#e6e2d8"/>
  <text x="20" y="28" font-size="12" font-weight="700" fill="#18181b">{}</text>
  <text x="550" y="28" font-size="12" font-weight="700" fill="#18181b">{}</text>
"##,
        escape_xml(loc.pick(
            "1) Alert Noise Compression (Raw -> Ontology Episodes)",
            "1) 과탐·오탐 압축 퍼널 (원본 경보 → 인과 에피소드)"
        )),
        escape_xml(loc.pick(
            "2) Composite Risk Driver Breakdown (0-100)",
            "2) 위험 지수 구성 요인 분석 (0-100)"
        )),
    );

    for (idx, (ko, en, val, col)) in rows.iter().enumerate() {
        let y = 52 + (idx as i32) * 32;
        let ratio = (*val as f64 / raw as f64).clamp(0.0, 1.0);
        let bw = if *val == 0 {
            4.0
        } else {
            (ratio * max_bar_w).max(12.0)
        };
        let lbl = loc.pick(en, ko);
        svg.push_str(&format!(
            r##"  <text x="20" y="{}" font-size="11" fill="#52525b">{}</text>
  <rect x="172" y="{}" width="290" height="14" rx="4" fill="#ece8df"/>
  <rect x="172" y="{}" width="{bw:.1}" height="14" rx="4" fill="{col}"/>
  <text x="492" y="{}" text-anchor="end" font-family="Consolas, monospace" font-size="11.5" font-weight="700" fill="#18181b">{}</text>
"##,
            y + 11,
            escape_xml(lbl),
            y,
            y,
            y + 11,
            val
        ));
    }

    // Right panel: 4 Risk Drivers
    let exec_pct: u32 = if onto.confirmed_intrusion_episodes > 0 {
        100
    } else if onto.suspected_compromise_episodes > 0 {
        55
    } else if onto.deflected_probe_episodes > 0 {
        15
    } else {
        0
    };
    let active_stages = onto
        .stage_metrics
        .iter()
        .filter(|s| s.confirmed_count > 0)
        .count() as u32;
    let kc_pct = ((active_stages * 100) / 8).min(100);
    let evasion_pct: u32 = if report.anti_forensics_detected {
        100
    } else if onto.fn_recovered_inferences > 0 {
        70
    } else {
        0
    };
    let blind_pct = 100u32.saturating_sub(onto.telemetry_completeness_pct);

    let drivers: [(&str, &str, u32, &str); 4] = [
        ("실행 · 침투 효과", "Verified Execution", exec_pct, "#b91c1c"),
        ("킬체인 단계 확산", "Kill-Chain Depth", kc_pct, "#c2410c"),
        ("방어회피 · 교차연쇄", "Evasion & Cross-Layer", evasion_pct, "#a16207"),
        ("미수집 증거 공백", "Telemetry Blind Spots", blind_pct, "#1e3a8a"),
    ];
    for (idx, (ko, en, pct, col)) in drivers.iter().enumerate() {
        let y = 52 + (idx as i32) * 32;
        let bw = ((*pct as f64 / 100.0) * 260.0).max(if *pct > 0 { 8.0 } else { 4.0 });
        let lbl = loc.pick(en, ko);
        svg.push_str(&format!(
            r##"  <text x="550" y="{}" font-size="11" fill="#52525b">{}</text>
  <rect x="708" y="{}" width="260" height="14" rx="4" fill="#ece8df"/>
  <rect x="708" y="{}" width="{bw:.1}" height="14" rx="4" fill="{col}"/>
  <text x="1022" y="{}" text-anchor="end" font-family="Consolas, monospace" font-size="11.5" font-weight="700" fill="#18181b">{pct}%</text>
"##,
            y + 11,
            escape_xml(lbl),
            y,
            y,
            y + 11,
        ));
    }

    svg.push_str("</svg>");
    svg
}

/// Render 6-Pillar On-Premises Telemetry Completeness & Blind-Spot SVG diagram.
#[must_use]
pub(crate) fn render_telemetry_coverage_svg(
    report: &OnPremAnalysisReport,
    loc: WorkbookLocale,
) -> String {
    let pillars = &report.ontology_inference.telemetry_pillars;
    if pillars.is_empty() {
        return String::new();
    }
    let w = 1040;
    let h = 114;
    let pad = 12;
    let gap = 10;
    let count = pillars.len() as i32;
    let cell_w = (w - pad * 2 - gap * (count - 1)) / count;

    let mut svg = format!(
        r##"<svg viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="6-Pillar Telemetry Completeness">
"##
    );
    for (idx, p) in pillars.iter().enumerate() {
        let x = pad + (idx as i32) * (cell_w + gap);
        let (bg, border, dot, status_ko, status_en, dash) = match p.status.as_str() {
            "observed" => ("#f0fdf4", "#bbf7d0", "#15803d", "관측 완료", "Observed", ""),
            "partial" => ("#fefce8", "#fde68a", "#a16207", "부분 관측", "Partial", ""),
            _ => ("#faf9f6", "#d4cfc3", "#71717a", "미수집 공백", "Missing", " stroke-dasharray=\"4,3\""),
        };
        let title = truncate_label(loc.pick(&p.label_en, &p.label_ko), 18);
        let st_lbl = loc.pick(status_en, status_ko);
        let meta = format!("{} files · {} ev", p.observed_files, p.observed_events);
        svg.push_str(&format!(
            r##"  <g>
    <rect x="{x}" y="8" width="{cell_w}" height="96" rx="10" fill="{bg}" stroke="{border}" stroke-width="1.2"{dash}/>
    <circle cx="{}" cy="26" r="4.5" fill="{dot}"/>
    <text x="{}" y="30" font-size="10.5" font-weight="700" fill="{dot}">{}</text>
    <text x="{}" y="58" font-size="11.5" font-weight="700" fill="#18181b">{}</text>
    <text x="{}" y="82" font-family="Consolas, monospace" font-size="10" fill="#71717a">{}</text>
  </g>
"##,
            x + 14,
            x + 24,
            escape_xml(st_lbl),
            x + 12,
            escape_xml(&title),
            x + 12,
            escape_xml(&meta),
        ));
    }
    svg.push_str("</svg>");
    svg
}
