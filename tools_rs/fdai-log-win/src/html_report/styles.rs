//! Premium standalone offline stylesheet for the `fdai-log-win` HTML security report.
//!
//! Zero external font/CDN dependencies; crisp modern Korean/English sans-serif typography,
//! quiet neutral borders (no colored left/top accent rails), fast custom hover tooltips for
//! truncated cells/nodes, server-first executive overview, and clean print-to-PDF support.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

/// The report is one file that loads nothing, so its own style and script are inline.
// fdai-ignore: fdai-ql/client-csp-unsafe-directive reason=self-contained file whose inserted values are escaped
pub const REPORT_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:;";

pub const REPORT_CSS: &str = r#"
:root {
  --canvas: #f5f7fb;
  --surface: #ffffff;
  --surface-subtle: #f8fafc;
  --surface-tint: #f1f5f9;
  --ink: #0f172a;
  --ink-secondary: #334155;
  --ink-muted: #64748b;
  --rule: #e2e8f0;
  --rule-strong: #cbd5e1;
  --crit: #b91c1c;
  --crit-bg: #fef2f2;
  --crit-border: #fecaca;
  --high: #c2410c;
  --high-bg: #fff7ed;
  --high-border: #fed7aa;
  --med: #a16207;
  --med-bg: #fefce8;
  --med-border: #fde68a;
  --ok: #0f766e;
  --ok-bg: #f0fdfa;
  --ok-border: #99f6e4;
  --accent: #1d4ed8;
  --accent-bg: #eff6ff;
  --accent-border: #bfdbfe;
  --sans: "Pretendard Variable", "Pretendard", "SUIT", "Segoe UI Variable", "Segoe UI", "Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans KR", -apple-system, BlinkMacSystemFont, sans-serif;
  --display: "Pretendard Variable", "Pretendard", "Segoe UI Variable Display", "Segoe UI", "Apple SD Gothic Neo", "Malgun Gothic", "Noto Sans KR", sans-serif;
  --mono: "Cascadia Code", "JetBrains Mono", "D2Coding", "Consolas", "SFMono-Regular", ui-monospace, monospace;
  --shadow-sm: 0 1px 2px rgba(15, 23, 42, 0.04), 0 1px 1px rgba(15, 23, 42, 0.02);
  --shadow-md: 0 6px 20px rgba(15, 23, 42, 0.06), 0 2px 6px rgba(15, 23, 42, 0.03);
}

* { box-sizing: border-box; }
html { scroll-behavior: smooth; }
body {
  margin: 0;
  background: var(--canvas);
  color: var(--ink);
  font-family: var(--sans);
  font-size: 14.5px;
  line-height: 1.68;
  letter-spacing: -0.01em;
  word-break: keep-all;
  overflow-wrap: break-word;
  -webkit-font-smoothing: antialiased;
  -moz-osx-font-smoothing: grayscale;
  text-rendering: optimizeLegibility;
}

.page {
  max-width: 1220px;
  margin: 0 auto;
  padding: 32px 28px 80px;
}

.masthead {
  border-bottom: 1px solid var(--rule-strong);
  padding: 0 0 16px;
  margin-bottom: 24px;
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
}
.masthead-brand {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  font-family: var(--display);
  font-size: 13.5px;
  letter-spacing: 0.04em;
  color: var(--ink);
  font-weight: 700;
}
.brand-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  border-radius: 8px;
  background: var(--ink);
  color: #ffffff;
  font-size: 12px;
  font-weight: 800;
  letter-spacing: 0;
}
.masthead-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 12px;
  color: var(--ink-muted);
  font-family: var(--mono);
}
.masthead-chip {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 999px;
  padding: 3px 10px;
  color: var(--ink-secondary);
}

.hero {
  display: grid;
  grid-template-columns: 1fr 248px;
  gap: 28px;
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 16px;
  padding: 30px 34px;
  margin-bottom: 18px;
  box-shadow: var(--shadow-md);
}
@media (max-width: 840px) { .hero { grid-template-columns: 1fr; padding: 24px; } }
.kicker {
  font-size: 11.5px;
  letter-spacing: 0.08em;
  text-transform: uppercase;
  color: var(--accent);
  font-weight: 700;
  margin-bottom: 8px;
}
.hero h1 {
  font-family: var(--display);
  font-size: 28px;
  line-height: 1.28;
  font-weight: 800;
  margin: 0 0 12px;
  letter-spacing: -0.025em;
  color: var(--ink);
}
.hero-lead {
  font-size: 15px;
  color: var(--ink-secondary);
  margin: 0 0 18px;
  line-height: 1.7;
}
.pill-row { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
.pill {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px 11px;
  border-radius: 999px;
  font-size: 12px;
  font-weight: 600;
  border: 1px solid var(--rule);
  background: var(--surface-subtle);
  color: var(--ink-secondary);
  white-space: nowrap;
}
.dot { width: 7px; height: 7px; border-radius: 50%; display: inline-block; flex-shrink: 0; }
.pill-crit { background: var(--crit-bg); border-color: var(--crit-border); color: var(--crit); }
.pill-crit .dot { background: var(--crit); }
.pill-high { background: var(--high-bg); border-color: var(--high-border); color: var(--high); }
.pill-high .dot { background: var(--high); }
.pill-med  { background: var(--med-bg);  border-color: var(--med-border);  color: var(--med); }
.pill-med .dot  { background: var(--med); }
.pill-ok   { background: var(--ok-bg);   border-color: var(--ok-border);   color: var(--ok); }
.pill-ok .dot   { background: var(--ok); }
.pill-accent { background: var(--accent-bg); border-color: var(--accent-border); color: var(--accent); }
.pill-accent .dot { background: var(--accent); }

.gauge-card {
  text-align: center;
  padding: 14px 12px 10px;
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  border-radius: 14px;
}
.gauge-caption { font-size: 12px; font-weight: 600; color: var(--ink-muted); margin-top: 2px; }

.notice-banner {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 12px;
  padding: 12px 16px;
  margin-bottom: 22px;
  font-size: 13px;
  color: var(--ink-secondary);
  display: flex;
  gap: 10px;
  align-items: center;
  box-shadow: var(--shadow-sm);
}
.notice-badge {
  font-weight: 700;
  white-space: nowrap;
  color: var(--med);
  background: var(--med-bg);
  border: 1px solid var(--med-border);
  border-radius: 999px;
  padding: 2px 10px;
  font-size: 11.5px;
}

/* Executive Overview: Analyzed Logs & Server-by-Server Problem Summary */
.overview-section {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 16px;
  padding: 24px 28px;
  margin-bottom: 22px;
  box-shadow: var(--shadow-md);
}
.overview-head {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 10px;
  margin-bottom: 16px;
  padding-bottom: 12px;
  border-bottom: 1px solid var(--rule);
}
.overview-head h2 {
  font-family: var(--display);
  font-size: 19px;
  font-weight: 800;
  margin: 0;
  letter-spacing: -0.02em;
  color: var(--ink);
}
.overview-sub { font-size: 12.5px; color: var(--ink-muted); }

.log-summary-strip {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(210px, 1fr));
  gap: 10px;
  margin-bottom: 20px;
}
.log-pill-card {
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  border-radius: 12px;
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 3px;
}
.log-pill-title { font-size: 13px; font-weight: 700; color: var(--ink); }
.log-pill-meta { font-size: 12px; color: var(--ink-muted); font-family: var(--mono); }

.kpi-grid {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 14px;
  margin-bottom: 24px;
}
@media (max-width: 920px) { .kpi-grid { grid-template-columns: repeat(2, 1fr); } }
@media (max-width: 520px) { .kpi-grid { grid-template-columns: 1fr; } }

.kpi-card {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 14px;
  padding: 18px 20px;
  box-shadow: var(--shadow-sm);
}
.kpi-label { font-size: 12.5px; color: var(--ink-muted); font-weight: 600; margin-bottom: 6px; }
.kpi-value {
  font-family: var(--display);
  font-size: 27px;
  font-weight: 800;
  line-height: 1.18;
  color: var(--ink);
  letter-spacing: -0.025em;
  font-variant-numeric: tabular-nums;
}
.kpi-sub { font-size: 12px; color: var(--ink-secondary); margin-top: 6px; }

.toc-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 30px;
  padding: 12px 16px;
  border-radius: 14px;
  border: 1px solid var(--rule);
  background: var(--surface);
  box-shadow: var(--shadow-sm);
}
.toc-link {
  text-decoration: none;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--ink-secondary);
  padding: 6px 13px;
  border-radius: 999px;
  border: 1px solid var(--rule);
  background: var(--surface-subtle);
  transition: background 0.14s ease, color 0.14s ease, border-color 0.14s ease;
}
.toc-link:hover { background: var(--ink); color: #ffffff; border-color: var(--ink); }

section.chapter { margin-bottom: 38px; }
.chapter-head {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 12px;
  margin-bottom: 12px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--rule-strong);
}
.chapter-num {
  font-family: var(--mono);
  font-size: 11.5px;
  color: var(--ink-muted);
  letter-spacing: 0.06em;
  text-transform: uppercase;
}
.chapter-head h2 {
  font-family: var(--display);
  font-size: 20.5px;
  font-weight: 800;
  margin: 0;
  letter-spacing: -0.02em;
  color: var(--ink);
}
.chapter-desc { font-size: 13.5px; color: var(--ink-secondary); margin: 0 0 16px; line-height: 1.65; }

.panel {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 16px;
  padding: 22px 26px;
  margin-bottom: 16px;
  box-shadow: var(--shadow-sm);
}
.panel-title {
  font-family: var(--display);
  font-size: 16.5px;
  font-weight: 700;
  margin: 0 0 12px;
  letter-spacing: -0.015em;
  color: var(--ink);
}

.svg-wrap { width: 100%; overflow-x: auto; padding: 4px 0; }
.svg-wrap svg { display: block; margin: 0 auto; max-width: 100%; height: auto; }
.svg-tip { cursor: help; }

.playbook-list { display: flex; flex-direction: column; gap: 14px; }
.play-card {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 16px;
  padding: 20px 24px;
  box-shadow: var(--shadow-sm);
}
.play-top {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}
.play-title-group { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
.play-order {
  font-family: var(--mono);
  font-size: 11.5px;
  font-weight: 700;
  color: var(--ink-muted);
  background: var(--surface-tint);
  border: 1px solid var(--rule);
  padding: 2px 8px;
  border-radius: 6px;
}
.play-title {
  font-family: var(--display);
  font-size: 16.5px;
  font-weight: 700;
  margin: 0;
  letter-spacing: -0.015em;
}
.play-why { font-size: 13.5px; color: var(--ink-secondary); margin: 0 0 12px; }
.play-steps {
  list-style: none;
  padding: 0;
  margin: 0 0 12px;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.play-steps li { display: flex; align-items: flex-start; gap: 10px; font-size: 13.5px; }
.play-steps input[type="checkbox"] {
  margin-top: 4px;
  accent-color: var(--ink);
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  cursor: pointer;
}
.play-steps label { cursor: pointer; }
.play-steps label.done { text-decoration: line-through; color: var(--ink-muted); }
.play-footer {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 10px;
  padding-top: 12px;
  border-top: 1px dashed var(--rule);
  font-size: 12.5px;
  color: var(--ink-muted);
}
.mono-chip {
  font-family: var(--mono);
  font-size: 12px;
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  padding: 2px 8px;
  border-radius: 6px;
  color: var(--ink);
  display: inline-block;
  max-width: 100%;
}

.episode-grid { display: grid; grid-template-columns: 1fr; gap: 14px; }
.ep-card {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 16px;
  padding: 20px 24px;
  box-shadow: var(--shadow-sm);
}
.ep-head {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}
.ep-title {
  font-family: var(--display);
  font-size: 16.5px;
  font-weight: 700;
  margin: 0;
  letter-spacing: -0.015em;
}
.ep-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  margin-bottom: 10px;
  font-size: 12px;
  color: var(--ink-muted);
  font-family: var(--mono);
}
.ep-rationale {
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  border-radius: 12px;
  padding: 12px 15px;
  font-size: 13.5px;
  color: var(--ink-secondary);
  margin: 10px 0;
}

.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
@media (max-width: 840px) { .two-col { grid-template-columns: 1fr; } }

.table-controls {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  margin-bottom: 14px;
  flex-wrap: wrap;
}
.search-input {
  padding: 8px 13px;
  border: 1px solid var(--rule-strong);
  border-radius: 10px;
  background: var(--surface);
  color: var(--ink);
  font-family: var(--sans);
  font-size: 13px;
  min-width: 260px;
  outline: none;
  transition: border-color 0.14s ease, box-shadow 0.14s ease;
}
.search-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px rgba(29, 78, 216, 0.12);
}

.table-scroll { overflow-x: auto; }
table { width: 100%; border-collapse: collapse; font-size: 13px; }
thead th {
  text-align: left;
  font-size: 11.5px;
  font-weight: 700;
  letter-spacing: 0.02em;
  color: var(--ink-muted);
  background: var(--surface-subtle);
  border-top: 1px solid var(--rule);
  border-bottom: 1.5px solid var(--rule-strong);
  padding: 10px 12px;
  white-space: nowrap;
}
tbody td {
  padding: 11px 12px;
  border-bottom: 1px solid var(--rule);
  vertical-align: top;
  color: var(--ink-secondary);
}
tbody tr:hover td { background: #fbfdff; }
tbody tr:last-child td { border-bottom: none; }
.num { text-align: right; font-variant-numeric: tabular-nums; font-family: var(--mono); }
.mono { font-family: var(--mono); font-size: 12px; }
.muted { color: var(--ink-muted); }

/* Clean truncation + instant hover tooltip affordance */
.trunc {
  display: inline-block;
  max-width: 260px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  vertical-align: bottom;
}
.trunc-wide { max-width: 340px; }
.trunc-sm { max-width: 170px; }
.cell-trunc {
  display: block;
  max-width: 100%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.data-table {
  width: 100%;
  table-layout: fixed;
}
.data-table th, .data-table td {
  overflow-wrap: break-word;
  word-break: keep-all;
}
.insight-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
  gap: 12px;
}
@media (max-width: 640px) { .insight-grid { grid-template-columns: 1fr; } }
.ic {
  font-family: var(--mono);
  font-size: 0.86em;
  background: var(--surface-tint);
  border: 1px solid var(--rule);
  border-radius: 5px;
  padding: 1px 6px;
  color: var(--ink);
  word-break: break-all;
}
.cmd-cell {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}
.cmd-cell .cell-trunc {
  flex: 1 1 auto;
  min-width: 0;
}
.trunc-2 {
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.tip-trigger {
  cursor: help;
  text-decoration: underline dotted var(--rule-strong);
  text-underline-offset: 3px;
}
.tip-trigger:hover, .tip-trigger:focus-visible {
  color: var(--ink);
  text-decoration-color: var(--accent);
  outline: none;
}

/* Instant custom floating tooltip (0ms show delay, smart viewport clamping) */
#fdai-tooltip {
  position: fixed;
  z-index: 9999;
  pointer-events: none;
  max-width: 440px;
  padding: 10px 14px;
  border-radius: 10px;
  background: rgba(15, 23, 42, 0.96);
  color: #f8fafc;
  font-family: var(--sans);
  font-size: 12.5px;
  line-height: 1.58;
  box-shadow: 0 12px 28px rgba(15, 23, 42, 0.24);
  border: 1px solid rgba(148, 163, 184, 0.22);
  opacity: 0;
  transform: translateY(3px);
  transition: opacity 0.07s ease, transform 0.07s ease;
  white-space: pre-wrap;
  word-break: break-word;
}
#fdai-tooltip.visible {
  opacity: 1;
  transform: translateY(0);
}

.copy-btn {
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  color: var(--ink-secondary);
  border-radius: 7px;
  padding: 4px 10px;
  font-family: var(--sans);
  font-size: 11.5px;
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
  transition: background 0.14s ease, color 0.14s ease;
}
.copy-btn:hover { background: var(--ink); color: #ffffff; border-color: var(--ink); }

.priority-rail {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 12px;
  margin-bottom: 14px;
}
@media (max-width: 780px) { .priority-rail { grid-template-columns: repeat(2, 1fr); } }
.priority-tier {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 12px;
  padding: 13px 16px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  box-shadow: var(--shadow-sm);
}
.priority-tier-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
  font-weight: 700;
}
.priority-tier-count {
  font-family: var(--display);
  font-size: 24px;
  font-weight: 800;
  color: var(--ink);
  font-variant-numeric: tabular-nums;
}
.priority-tier-sla { font-size: 11.5px; color: var(--ink-muted); }

.progress-bar-wrap {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 12px;
  padding: 13px 16px;
  margin-bottom: 16px;
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
}
.progress-label { font-size: 12.5px; font-weight: 700; color: var(--ink-secondary); white-space: nowrap; }
.progress-track {
  flex: 1;
  min-width: 180px;
  height: 8px;
  background: var(--surface-tint);
  border: 1px solid var(--rule);
  border-radius: 999px;
  overflow: hidden;
}
.progress-fill {
  height: 100%;
  width: 0%;
  background: var(--ok);
  border-radius: 999px;
  transition: width 0.2s ease;
}
.progress-stat { font-family: var(--mono); font-size: 12px; color: var(--ink); font-weight: 700; }

.filter-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 14px;
}
.filter-btn {
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  color: var(--ink-secondary);
  border-radius: 999px;
  padding: 6px 14px;
  font-family: var(--sans);
  font-size: 12.5px;
  font-weight: 600;
  cursor: pointer;
  transition: background 0.14s ease, color 0.14s ease, border-color 0.14s ease;
}
.filter-btn:hover { background: var(--surface-tint); color: var(--ink); }
.filter-btn.active { background: var(--ink); color: #ffffff; border-color: var(--ink); }

.tag-strip {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 8px 0 12px;
}
.tag-chip {
  font-family: var(--mono);
  font-size: 11.5px;
  padding: 3px 9px;
  border-radius: 7px;
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  color: var(--ink-secondary);
}
.tag-chip.tip-trigger { text-decoration: none; }
.tag-chip.tip-trigger:hover {
  background: var(--accent-bg);
  border-color: var(--accent-border);
  color: var(--accent);
}

/* Detailed Pattern Explanation List */
.pattern-detail-sub {
  margin-top: 6px;
  font-size: 12.5px;
  color: var(--ink-secondary);
  line-height: 1.6;
}
.pattern-meta-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 6px;
  font-size: 12px;
  color: var(--ink-muted);
}

/* Glossary & Attack Pattern Dictionary Grid */
.glossary-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 14px;
}
@media (max-width: 840px) { .glossary-grid { grid-template-columns: 1fr; } }
.glossary-card {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 14px;
  padding: 18px 20px;
  box-shadow: var(--shadow-sm);
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.glossary-card.is-detected {
  background: #fffdfb;
  border-color: var(--high-border);
}
.glossary-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.glossary-term {
  font-family: var(--display);
  font-size: 15px;
  font-weight: 700;
  color: var(--ink);
  margin: 0;
}
.glossary-body { font-size: 13px; color: var(--ink-secondary); margin: 0; line-height: 1.62; }
.glossary-meta {
  font-size: 12.5px;
  color: var(--ink-secondary);
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  border-radius: 10px;
  padding: 9px 12px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.colophon {
  margin-top: 48px;
  padding-top: 18px;
  border-top: 1px solid var(--rule-strong);
  font-size: 12px;
  color: var(--ink-muted);
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 10px;
}

@media print {
  body { background: #ffffff; font-size: 12px; }
  .page { max-width: 100%; padding: 0; }
  .toc-bar, .search-input, .copy-btn, .filter-bar, .progress-bar-wrap, #fdai-tooltip { display: none !important; }
  .hero, .overview-section, .panel, .play-card, .ep-card, .kpi-card, .glossary-card {
    break-inside: avoid;
    box-shadow: none;
  }
}
"#;
