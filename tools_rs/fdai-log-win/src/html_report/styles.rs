//! Magazine-grade archival editorial stylesheet for the standalone offline HTML report.
//!
//! Zero external font/CDN dependencies; uses quiet neutral hairlines, warm paper background,
//! crisp ink typography, restrained semantic badges, and clean print-to-PDF support.
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub const EDITORIAL_CSS: &str = r#"
:root {
  --paper: #faf9f6;
  --surface: #ffffff;
  --surface-subtle: #f5f3ee;
  --ink: #18181b;
  --ink-secondary: #52525b;
  --ink-muted: #71717a;
  --rule: #e6e2d8;
  --rule-strong: #d4cfc3;
  --crit: #b91c1c;
  --crit-bg: #fef2f2;
  --crit-border: #fecaca;
  --high: #c2410c;
  --high-bg: #fff7ed;
  --high-border: #fed7aa;
  --med: #a16207;
  --med-bg: #fefce8;
  --med-border: #fde68a;
  --ok: #15803d;
  --ok-bg: #f0fdf4;
  --ok-border: #bbf7d0;
  --accent: #1e3a8a;
  --accent-bg: #eff6ff;
  --accent-border: #bfdbfe;
  --serif: "Georgia", "Noto Serif KR", "Batang", "Times New Roman", serif;
  --sans: "Pretendard", "Malgun Gothic", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
  --mono: "Cascadia Mono", "Consolas", "SFMono-Regular", ui-monospace, monospace;
}

* { box-sizing: border-box; }
html { scroll-behavior: smooth; }
body {
  margin: 0;
  background: var(--paper);
  color: var(--ink);
  font-family: var(--sans);
  font-size: 14.5px;
  line-height: 1.65;
  -webkit-font-smoothing: antialiased;
}

.page {
  max-width: 1180px;
  margin: 0 auto;
  padding: 36px 28px 72px;
}

.masthead {
  border-top: 2px solid var(--ink);
  border-bottom: 1px solid var(--rule-strong);
  padding: 14px 0 18px;
  margin-bottom: 28px;
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: baseline;
  gap: 12px;
}
.masthead-brand {
  font-family: var(--serif);
  font-size: 13px;
  letter-spacing: 0.14em;
  text-transform: uppercase;
  color: var(--ink-secondary);
  font-weight: 700;
}
.masthead-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 14px;
  font-size: 12px;
  color: var(--ink-muted);
  font-family: var(--mono);
}

.hero {
  display: grid;
  grid-template-columns: 1fr 240px;
  gap: 28px;
  align-items: center;
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 14px;
  padding: 30px 32px;
  margin-bottom: 20px;
  box-shadow: 0 1px 2px rgba(24, 24, 27, 0.03);
}
@media (max-width: 820px) { .hero { grid-template-columns: 1fr; } }
.kicker {
  font-size: 11.5px;
  letter-spacing: 0.12em;
  text-transform: uppercase;
  color: var(--accent);
  font-weight: 700;
  margin-bottom: 8px;
}
.hero h1 {
  font-family: var(--serif);
  font-size: 30px;
  line-height: 1.25;
  font-weight: 700;
  margin: 0 0 12px;
  letter-spacing: -0.02em;
}
.hero-lead {
  font-size: 15px;
  color: var(--ink-secondary);
  margin: 0 0 18px;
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
  padding: 10px 8px 6px;
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  border-radius: 12px;
}
.gauge-caption { font-size: 11.5px; color: var(--ink-muted); margin-top: 2px; }

.notice-banner {
  background: var(--med-bg);
  border: 1px solid var(--med-border);
  border-radius: 10px;
  padding: 12px 16px;
  margin-bottom: 24px;
  font-size: 13px;
  color: #78350f;
  display: flex;
  gap: 10px;
  align-items: flex-start;
}
.notice-badge { font-weight: 700; white-space: nowrap; color: var(--med); }

.kpi-grid {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 14px;
  margin-bottom: 28px;
}
@media (max-width: 900px) { .kpi-grid { grid-template-columns: repeat(2, 1fr); } }
@media (max-width: 520px) { .kpi-grid { grid-template-columns: 1fr; } }

.kpi-card {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 12px;
  padding: 18px 20px;
}
.kpi-label { font-size: 12px; color: var(--ink-muted); font-weight: 600; margin-bottom: 6px; }
.kpi-value {
  font-family: var(--serif);
  font-size: 28px;
  font-weight: 700;
  line-height: 1.15;
  color: var(--ink);
  font-variant-numeric: tabular-nums;
}
.kpi-sub { font-size: 12px; color: var(--ink-secondary); margin-top: 6px; }

.toc-bar {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 28px;
  padding-bottom: 14px;
  border-bottom: 1px solid var(--rule);
}
.toc-link {
  text-decoration: none;
  font-size: 12.5px;
  font-weight: 600;
  color: var(--ink-secondary);
  padding: 5px 12px;
  border-radius: 999px;
  border: 1px solid var(--rule);
  background: var(--surface);
  transition: background 0.15s, color 0.15s;
}
.toc-link:hover { background: var(--ink); color: var(--surface); border-color: var(--ink); }

section.chapter { margin-bottom: 36px; }
.chapter-head {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 12px;
  margin-bottom: 14px;
  padding-bottom: 8px;
  border-bottom: 1px solid var(--rule-strong);
}
.chapter-num {
  font-family: var(--mono);
  font-size: 11.5px;
  color: var(--ink-muted);
  letter-spacing: 0.08em;
  text-transform: uppercase;
}
.chapter-head h2 {
  font-family: var(--serif);
  font-size: 22px;
  font-weight: 700;
  margin: 0;
  letter-spacing: -0.01em;
}
.chapter-desc { font-size: 13.5px; color: var(--ink-secondary); margin: 0 0 16px; }

.panel {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 14px;
  padding: 22px 24px;
  margin-bottom: 16px;
}

.svg-wrap { width: 100%; overflow-x: auto; padding: 4px 0; }
.svg-wrap svg { display: block; margin: 0 auto; max-width: 100%; height: auto; }

.playbook-list { display: flex; flex-direction: column; gap: 14px; }
.play-card {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 14px;
  padding: 20px 24px;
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
.play-order { font-family: var(--mono); font-size: 12px; font-weight: 700; color: var(--ink-muted); }
.play-title { font-family: var(--serif); font-size: 17.5px; font-weight: 700; margin: 0; }
.play-why { font-size: 13.5px; color: var(--ink-secondary); margin: 0 0 12px; }
.play-steps {
  list-style: none;
  padding: 0;
  margin: 0 0 12px;
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.play-steps li { display: flex; align-items: flex-start; gap: 9px; font-size: 13.5px; }
.play-steps input[type="checkbox"] {
  margin-top: 4px;
  accent-color: var(--ink);
  width: 15px;
  height: 15px;
  flex-shrink: 0;
}
.play-steps label.done { text-decoration: line-through; color: var(--ink-muted); }
.play-footer {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 10px;
  padding-top: 10px;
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
}

.episode-grid { display: grid; grid-template-columns: 1fr; gap: 14px; }
.ep-card {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 14px;
  padding: 20px 24px;
}
.ep-head {
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}
.ep-title { font-family: var(--serif); font-size: 17px; font-weight: 700; margin: 0; }
.ep-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-bottom: 10px;
  font-size: 12px;
  color: var(--ink-muted);
  font-family: var(--mono);
}
.ep-rationale {
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  border-radius: 10px;
  padding: 11px 14px;
  font-size: 13px;
  color: var(--ink-secondary);
  margin: 10px 0;
}

.two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; }
@media (max-width: 820px) { .two-col { grid-template-columns: 1fr; } }

.table-controls {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 12px;
  margin-bottom: 12px;
  flex-wrap: wrap;
}
.search-input {
  padding: 7px 12px;
  border: 1px solid var(--rule-strong);
  border-radius: 8px;
  background: var(--surface);
  color: var(--ink);
  font-size: 13px;
  min-width: 240px;
}
.table-scroll { overflow-x: auto; }
table { width: 100%; border-collapse: collapse; font-size: 13px; }
thead th {
  text-align: left;
  font-size: 11.5px;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--ink-muted);
  border-bottom: 1.5px solid var(--rule-strong);
  padding: 9px 10px;
  white-space: nowrap;
}
tbody td { padding: 9px 10px; border-bottom: 1px solid var(--rule); vertical-align: top; }
tbody tr:last-child td { border-bottom: none; }
.num { text-align: right; font-variant-numeric: tabular-nums; font-family: var(--mono); }
.mono { font-family: var(--mono); font-size: 12px; }
.muted { color: var(--ink-muted); }

.copy-btn {
  border: 1px solid var(--rule-strong);
  background: var(--surface);
  color: var(--ink-secondary);
  border-radius: 6px;
  padding: 3px 9px;
  font-size: 11.5px;
  cursor: pointer;
}
.copy-btn:hover { background: var(--ink); color: var(--surface); }

.priority-rail {
  display: grid;
  grid-template-columns: repeat(4, 1fr);
  gap: 10px;
  margin-bottom: 14px;
}
@media (max-width: 780px) { .priority-rail { grid-template-columns: repeat(2, 1fr); } }
.priority-tier {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 10px;
  padding: 12px 14px;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.priority-tier-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  font-size: 12px;
  font-weight: 700;
}
.priority-tier-count {
  font-family: var(--serif);
  font-size: 22px;
  font-weight: 700;
  color: var(--ink);
  font-variant-numeric: tabular-nums;
}
.priority-tier-sla { font-size: 11.5px; color: var(--ink-muted); }

.progress-bar-wrap {
  background: var(--surface);
  border: 1px solid var(--rule);
  border-radius: 10px;
  padding: 12px 16px;
  margin-bottom: 16px;
  display: flex;
  align-items: center;
  gap: 14px;
  flex-wrap: wrap;
}
.progress-label { font-size: 12.5px; font-weight: 600; color: var(--ink-secondary); white-space: nowrap; }
.progress-track {
  flex: 1;
  min-width: 180px;
  height: 8px;
  background: var(--surface-subtle);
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
  padding: 5px 13px;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: background 0.15s, color 0.15s;
}
.filter-btn:hover { background: var(--surface-subtle); color: var(--ink); }
.filter-btn.active { background: var(--ink); color: var(--surface); border-color: var(--ink); }

.tag-strip {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin: 8px 0 10px;
}
.tag-chip {
  font-family: var(--mono);
  font-size: 11px;
  padding: 2px 8px;
  border-radius: 6px;
  background: var(--surface-subtle);
  border: 1px solid var(--rule);
  color: var(--ink-secondary);
}

.colophon {
  margin-top: 44px;
  padding-top: 16px;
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
  .toc-bar, .search-input, .copy-btn, .filter-bar, .progress-bar-wrap { display: none !important; }
  .hero, .panel, .play-card, .ep-card, .kpi-card { break-inside: avoid; box-shadow: none; }
}
"#;
