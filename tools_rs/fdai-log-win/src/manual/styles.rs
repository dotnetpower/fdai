//! Self-contained stylesheet for the standalone `fdai-log-win` HTML manual.
//! Pure monochrome editorial technical-reference typography designed for calm
//! on-screen reading and crisp A4 printing (zero color highlight boxes or accent stripes).
#![forbid(unsafe_code)]
#![deny(clippy::all)]

pub const MANUAL_CSS: &str = r#"
:root {
  --bg: #ffffff;
  --sidebar-bg: #fafbfc;
  --surface: #ffffff;
  --surface-subtle: #f4f6f8;
  --surface-row-alt: #f9fafb;
  --surface-hover: #eef2f6;
  --code-bg: #f1f5f9;
  --ink: #0f172a;
  --ink-body: #1e293b;
  --ink-secondary: #334155;
  --ink-muted: #475569;
  --focus-ring: #1d4ed8;
  --border: #d8dee6;
  --border-strong: #94a3b8;
  --sev-critical: #991b1b;
  --sev-high: #9a3412;
  --sev-medium: #713f12;
  --sev-low: #334155;
  --state-ok: #166534;
  --sidebar-w: 288px;
}

* { box-sizing: border-box; }

html {
  font-size: 100%;
  scroll-behavior: smooth;
  background: var(--bg);
}

body {
  margin: 0;
  background: var(--bg);
  color: var(--ink-body);
  font-family: "Pretendard", "Noto Sans KR", "Malgun Gothic", "Apple SD Gothic Neo", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
  font-size: 1rem;
  line-height: 1.75;
  word-break: keep-all;
  overflow-wrap: break-word;
  -webkit-font-smoothing: antialiased;
  text-rendering: optimizeLegibility;
}

code, pre, .mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", monospace;
}

code {
  font-size: 0.9em;
  color: var(--ink);
}

:focus-visible {
  outline: 2px solid var(--focus-ring);
  outline-offset: 2px;
}

.print-only { display: none; }

/* Layout Shell */
.app-shell {
  display: grid;
  grid-template-columns: var(--sidebar-w) minmax(0, 1fr);
  min-height: 100vh;
}

/* Minimal Monochrome Sidebar (No Color Highlights or Left Accent Bars) */
.sidebar {
  position: sticky;
  top: 0;
  height: 100vh;
  overflow-y: auto;
  background: var(--sidebar-bg);
  color: var(--ink-body);
  padding: 28px 20px 36px;
  border-right: 1px solid var(--border);
}

.brand-block {
  padding-bottom: 16px;
  margin-bottom: 22px;
  border-bottom: 1px solid var(--border);
}

.brand-kicker {
  font-size: 0.8125rem;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
  font-weight: 700;
}

.brand-title {
  font-size: 1.25rem;
  font-weight: 700;
  color: var(--ink);
  margin: 4px 0 4px;
  letter-spacing: -0.02em;
}

.brand-meta {
  font-size: 0.875rem;
  color: var(--ink-muted);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}

.side-group {
  margin: 22px 0 8px;
  padding: 0 6px;
  font-size: 0.8125rem;
  font-weight: 700;
  letter-spacing: 0.05em;
  text-transform: uppercase;
  color: var(--ink-muted);
}

.side-nav {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.side-nav a,
.ver-nav-btn {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  width: 100%;
  text-align: left;
  padding: 6px 8px;
  border-radius: 4px;
  border: 0;
  background: transparent;
  color: var(--ink-secondary);
  text-decoration: none;
  font-size: 0.9375rem;
  font-weight: 450;
  line-height: 1.48;
  cursor: pointer;
  transition: color 0.12s, background 0.12s;
}

.side-nav a:hover,
.ver-nav-btn:hover {
  background: var(--surface-hover);
  color: var(--ink);
}

.side-nav a.active,
.ver-nav-btn.active {
  background: transparent;
  color: var(--ink);
  font-weight: 700;
}

.ver-nav-btn.active span:first-child {
  text-decoration: underline;
  text-decoration-thickness: 1.5px;
  text-underline-offset: 4px;
}

.nav-idx {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.8125rem;
  color: var(--ink-muted);
  margin-right: 6px;
}

.side-nav a.active .nav-idx {
  color: var(--ink);
}

.ver-date-sub {
  font-size: 0.8125rem;
  color: var(--ink-muted);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  white-space: nowrap;
}

.ver-nav-btn.active .ver-date-sub {
  color: var(--ink);
}

.side-print-box {
  margin-top: 24px;
  padding-top: 16px;
  border-top: 1px solid var(--border);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 8px 14px;
  border-radius: 4px;
  border: 1px solid var(--border-strong);
  background: #ffffff;
  color: var(--ink);
  font-size: 0.875rem;
  font-weight: 600;
  cursor: pointer;
  transition: background 0.12s, border-color 0.12s;
}

.btn:hover {
  background: var(--surface-subtle);
  border-color: var(--ink);
}

/* Main Document Column */
.main-col {
  padding: 36px 56px 96px;
  max-width: 1060px;
  width: 100%;
  margin: 0 auto;
}

/* Minimal Utility Bar */
.util-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding-bottom: 14px;
  margin-bottom: 32px;
  border-bottom: 1px solid var(--border);
  font-size: 0.875rem;
  color: var(--ink-secondary);
}

.util-status {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.util-reset {
  background: none;
  border: 0;
  padding: 0;
  color: var(--ink);
  font-size: 0.875rem;
  font-weight: 600;
  text-decoration: underline;
  text-underline-offset: 3px;
  cursor: pointer;
}

.util-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

/* Editorial Document Header (No Hero Banner, Pure Typography) */
.doc-header {
  padding-bottom: 32px;
  border-bottom: 1.5px solid var(--ink);
}

.doc-category {
  font-size: 0.8125rem;
  letter-spacing: 0.06em;
  text-transform: uppercase;
  color: var(--ink-muted);
  font-weight: 700;
  margin-bottom: 10px;
}

.doc-header h1 {
  margin: 0 0 14px;
  font-size: 2rem;
  line-height: 1.28;
  font-weight: 700;
  letter-spacing: -0.025em;
  color: var(--ink);
}

.doc-lead {
  margin: 0 0 24px;
  max-width: 72ch;
  font-size: 1.0625rem;
  line-height: 1.75;
  color: var(--ink-body);
}

.doc-meta-strip {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 16px;
  padding-top: 18px;
  border-top: 1px solid var(--border);
}

.meta-cell-lbl {
  font-size: 0.8125rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--ink-muted);
  font-weight: 600;
  margin-bottom: 4px;
}

.meta-cell-val {
  font-size: 0.96875rem;
  font-weight: 600;
  color: var(--ink);
}

/* Document Sections (Flat Editorial Layout) */
.doc-section {
  margin-top: 56px;
  padding-top: 36px;
  border-top: 1px solid var(--border);
}

.doc-section:first-of-type {
  margin-top: 40px;
  padding-top: 0;
  border-top: 0;
}

.sec-head {
  margin-bottom: 16px;
}

.sec-kicker {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.8125rem;
  font-weight: 700;
  color: var(--ink-muted);
  letter-spacing: 0.06em;
  margin-bottom: 4px;
}

.sec-head h2 {
  margin: 0;
  font-size: 1.5rem;
  line-height: 1.35;
  font-weight: 700;
  letter-spacing: -0.015em;
  color: var(--ink);
}

.sec-intro {
  margin: 0 0 22px;
  max-width: 74ch;
  font-size: 1rem;
  color: var(--ink-secondary);
}

h3.sub-heading {
  margin: 34px 0 10px;
  font-size: 1.1875rem;
  line-height: 1.4;
  font-weight: 700;
  color: var(--ink);
  letter-spacing: -0.01em;
}

.sub-intro {
  margin: 0 0 16px;
  max-width: 74ch;
  font-size: 0.96875rem;
  color: var(--ink-secondary);
}

/* Diagrams */
.diagram-figure {
  margin: 22px 0 28px;
  padding: 16px 14px 12px;
  background: var(--surface-subtle);
  border: 1px solid var(--border);
  border-radius: 5px;
  overflow-x: auto;
}

.manual-svg {
  display: block;
  width: 100%;
  height: auto;
  min-width: 680px;
}

.diagram-caption {
  margin-top: 10px;
  font-size: 0.875rem;
  color: var(--ink-secondary);
  text-align: center;
}

/* Clean Definition Columns */
.principle-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 24px;
  margin-top: 22px;
  padding-top: 20px;
  border-top: 1px solid var(--border);
}

.principle-item h3 {
  margin: 0 0 8px;
  font-size: 1.0625rem;
  font-weight: 700;
  color: var(--ink);
}

.principle-item p {
  margin: 0;
  font-size: 0.9375rem;
  color: var(--ink-secondary);
  line-height: 1.7;
}

/* Calm Note / Analogy Callout (Monochrome) */
.note-box {
  background: var(--surface-subtle);
  border: 1px solid var(--border);
  border-radius: 4px;
  padding: 12px 16px;
  margin: 10px 0 14px;
  font-size: 0.9375rem;
  line-height: 1.68;
  color: var(--ink-body);
}

.note-label {
  font-size: 0.875rem;
  font-weight: 700;
  color: var(--ink);
  margin-right: 6px;
}

/* Reference Tables */
.manual-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.9375rem;
  line-height: 1.62;
  margin: 16px 0 26px;
}

.manual-table th,
.manual-table td {
  border-bottom: 1px solid var(--border);
  padding: 11px 12px;
  text-align: left;
  vertical-align: top;
}

.manual-table thead th {
  border-top: 1.5px solid var(--ink);
  border-bottom: 1.5px solid var(--border-strong);
  background: var(--surface-subtle);
  color: var(--ink);
  font-size: 0.875rem;
  font-weight: 700;
  white-space: nowrap;
}

.manual-table tbody tr:nth-child(even) td {
  background: var(--surface-row-alt);
}

.manual-table tbody tr:hover td {
  background: var(--surface-hover);
}

.num-col {
  text-align: right;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  white-space: nowrap;
}

.cell-mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 0.875rem;
  color: var(--ink);
}

.cell-primary {
  color: var(--ink);
  font-weight: 500;
  margin-bottom: 4px;
}

.cell-sub {
  font-size: 0.875rem;
  color: var(--ink-secondary);
  line-height: 1.58;
}

.cell-muted {
  font-size: 0.875rem;
  color: var(--ink-muted);
}

.cell-nowrap {
  white-space: nowrap;
}

.row-total td {
  font-weight: 700;
  background: var(--surface-subtle) !important;
  color: var(--ink);
}

/* Domain & Attack Reference List */
.entry-list {
  display: flex;
  flex-direction: column;
}

.entry-item {
  padding: 22px 0;
  border-bottom: 1px solid var(--border);
}

.entry-item:first-child {
  border-top: 1px solid var(--border);
}

.entry-head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 8px;
}

.entry-title {
  margin: 0;
  font-size: 1.125rem;
  font-weight: 700;
  color: var(--ink);
}

.entry-meta {
  font-size: 0.875rem;
  color: var(--ink-muted);
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
}

.entry-summary {
  margin: 0 0 12px;
  font-size: 0.96875rem;
  color: var(--ink-secondary);
  max-width: 74ch;
}

.kv-grid {
  display: grid;
  grid-template-columns: 132px minmax(0, 1fr);
  gap: 6px 16px;
  font-size: 0.9375rem;
  margin: 0;
}

.kv-grid dt {
  color: var(--ink-secondary);
  font-weight: 700;
}

.kv-grid dd {
  margin: 0;
  color: var(--ink-body);
}

/* 4-Step Incident Response Playbook Strip */
.playbook-box {
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px dashed var(--border-strong);
}

.playbook-title {
  font-size: 0.9375rem;
  font-weight: 700;
  color: var(--ink);
  margin: 0 0 10px;
}

.playbook-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px 20px;
}

.playbook-step {
  font-size: 0.9375rem;
  color: var(--ink-body);
  line-height: 1.65;
}

.playbook-step-lbl {
  display: block;
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.8125rem;
  font-weight: 700;
  color: var(--ink-muted);
  margin-bottom: 3px;
}

/* Concrete Classification Scenarios */
.scenario-list {
  display: flex;
  flex-direction: column;
  gap: 16px;
  margin: 16px 0 28px;
}

.scenario-item {
  border: 1px solid var(--border);
  border-radius: 5px;
  padding: 18px 20px;
  background: #ffffff;
}

.scenario-head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 10px;
  padding-bottom: 10px;
  border-bottom: 1px solid var(--border);
}

.scenario-head h4 {
  margin: 0;
  font-size: 1.0625rem;
  font-weight: 700;
  color: var(--ink);
}

.scenario-tag {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.8125rem;
  font-weight: 700;
  color: var(--ink-secondary);
}

/* Light Code Paths & Command Blocks */
.path-code {
  display: inline-block;
  padding: 2px 7px;
  background: var(--code-bg);
  border: 1px solid var(--border);
  border-radius: 3px;
  font-size: 0.875rem;
  color: var(--ink);
  word-break: break-all;
}

.cmd-block {
  background: var(--code-bg);
  color: var(--ink);
  border: 1px solid var(--border-strong);
  border-radius: 5px;
  padding: 16px 18px;
  overflow-x: auto;
  font-size: 0.875rem;
  line-height: 1.68;
  margin: 12px 0 22px;
}

/* Severity Text Indicators (High-Contrast WCAG AAA Ink + Shape, Print-Safe) */
.sev-tag {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 0.875rem;
  font-weight: 700;
  white-space: nowrap;
}

.sev-critical { color: var(--sev-critical); }
.sev-high { color: var(--sev-high); }
.sev-medium { color: var(--sev-medium); }
.sev-low { color: var(--sev-low); }

/* 4-State Verdict Grid */
.verdict-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
  margin: 18px 0 26px;
}

.verdict-item {
  border: 1px solid var(--border);
  border-radius: 5px;
  padding: 18px 20px;
  background: #ffffff;
}

.verdict-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  padding-bottom: 10px;
  margin-bottom: 12px;
  border-bottom: 1px solid var(--border);
}

.verdict-title {
  font-size: 1.0625rem;
  font-weight: 700;
  color: var(--ink);
}

.verdict-code {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.8125rem;
  color: var(--ink-muted);
}

.verdict-item p {
  margin: 0 0 10px;
  font-size: 0.9375rem;
  color: var(--ink-secondary);
}

.verdict-item p:last-child {
  margin-bottom: 0;
  color: var(--ink-body);
}

/* 6 Consistency Criteria List */
.criteria-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
  margin: 18px 0 26px;
}

.criteria-item {
  border: 1px solid var(--border);
  border-radius: 5px;
  padding: 18px 20px;
  background: #ffffff;
}

.criteria-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 8px;
}

.criteria-num {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.875rem;
  font-weight: 700;
  color: var(--ink);
}

.criteria-id {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.8125rem;
  color: var(--ink-muted);
}

.criteria-item h4 {
  margin: 0 0 8px;
  font-size: 1.0625rem;
  font-weight: 700;
  color: var(--ink);
}

.criteria-item p {
  margin: 0 0 8px;
  font-size: 0.9375rem;
  color: var(--ink-secondary);
}

.criteria-item p:last-child { margin-bottom: 0; }

/* Filter Bar for 154 Detection Items */
.filter-bar {
  display: grid;
  grid-template-columns: minmax(200px, 1.5fr) repeat(3, minmax(128px, 1fr)) auto;
  gap: 8px;
  padding: 14px;
  background: var(--surface-subtle);
  border: 1px solid var(--border);
  border-radius: 5px;
  margin: 18px 0 12px;
}

.filter-bar input,
.filter-bar select {
  width: 100%;
  padding: 9px 11px;
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  font-size: 0.9375rem;
  background: #ffffff;
  color: var(--ink);
}

.filter-bar input::placeholder {
  color: var(--ink-muted);
}

.filter-bar input:focus,
.filter-bar select:focus {
  outline: 2px solid var(--focus-ring);
  outline-offset: 1px;
  border-color: var(--ink);
}

.filter-status {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 0.875rem;
  color: var(--ink-secondary);
  margin-bottom: 12px;
}

/* Clean Accordion List for Full Detection Catalog */
.rule-list {
  border-top: 1.5px solid var(--ink);
}

details.rule-item {
  border-bottom: 1px solid var(--border);
  background: #ffffff;
}

details.rule-item[hidden] { display: none; }

details.rule-item summary {
  list-style: none;
  cursor: pointer;
  padding: 12px 10px;
  display: grid;
  grid-template-columns: 196px 84px minmax(0, 1fr) auto;
  align-items: baseline;
  gap: 12px;
  transition: background 0.1s;
}

details.rule-item summary::-webkit-details-marker { display: none; }
details.rule-item summary:hover { background: var(--surface-hover); }
details.rule-item[open] summary {
  background: var(--surface-subtle);
  border-bottom: 1px solid var(--border);
}

.rule-id {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.875rem;
  font-weight: 700;
  color: var(--ink);
}

.rule-title {
  font-size: 0.96875rem;
  font-weight: 600;
  color: var(--ink);
}

.rule-meta {
  font-size: 0.8125rem;
  color: var(--ink-muted);
  white-space: nowrap;
}

.rule-body {
  padding: 16px 18px 20px;
  background: #ffffff;
}

.rule-detail-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 14px 22px;
  margin-top: 12px;
}

.rule-field {
  font-size: 0.9375rem;
  color: var(--ink-body);
}

.rule-field-lbl {
  font-size: 0.8125rem;
  font-weight: 700;
  color: var(--ink-muted);
  margin-bottom: 4px;
}

/* Report Reading Steps & FAQ */
.step-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
  margin: 16px 0 26px;
}

.step-card {
  border: 1px solid var(--border);
  border-radius: 5px;
  padding: 16px 18px;
  background: #ffffff;
}

.step-kicker {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.8125rem;
  font-weight: 700;
  color: var(--ink-muted);
  margin-bottom: 4px;
}

.step-card h4 {
  margin: 0 0 8px;
  font-size: 1rem;
  font-weight: 700;
  color: var(--ink);
}

.step-card p {
  margin: 0;
  font-size: 0.9375rem;
  color: var(--ink-secondary);
}

.faq-list {
  border-top: 1.5px solid var(--ink);
  margin: 16px 0 26px;
}

details.faq-item {
  border-bottom: 1px solid var(--border);
}

details.faq-item summary {
  list-style: none;
  cursor: pointer;
  padding: 14px 8px;
  font-size: 1rem;
  font-weight: 600;
  color: var(--ink);
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 12px;
}

details.faq-item summary::-webkit-details-marker { display: none; }
details.faq-item summary::after {
  content: "+";
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  color: var(--ink-secondary);
  font-weight: 600;
}

details.faq-item[open] summary::after {
  content: "-";
}

details.faq-item summary:hover {
  background: var(--surface-hover);
}

.faq-ans {
  padding: 4px 8px 16px;
  font-size: 0.9375rem;
  line-height: 1.72;
  color: var(--ink-body);
  max-width: 76ch;
}

/* Changelog Timeline */
.release-item {
  padding: 20px 0;
  border-bottom: 1px solid var(--border);
}

.release-item:first-child {
  border-top: 1px solid var(--border);
}

.release-item.highlighted {
  background: var(--surface-subtle);
  padding: 20px 18px;
  border-radius: 5px;
  border: 1px solid var(--border-strong);
}

.release-head {
  display: flex;
  flex-wrap: wrap;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 8px;
}

.release-ver {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 1.0625rem;
  font-weight: 700;
  color: var(--ink);
}

.release-date {
  font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.875rem;
  color: var(--ink-muted);
  margin-left: 8px;
}

.release-item h3 {
  margin: 0 0 8px;
  font-size: 1.0625rem;
  font-weight: 700;
  color: var(--ink);
}

.release-item p {
  margin: 0 0 10px;
  font-size: 0.96875rem;
  color: var(--ink-secondary);
}

.release-bullets {
  margin: 0 0 12px;
  padding-left: 20px;
  font-size: 0.9375rem;
  color: var(--ink-body);
}

.release-bullets li { margin-bottom: 5px; }

.release-scope {
  font-size: 0.875rem;
  color: var(--ink-secondary);
}

/* Operations Split */
.two-col {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 24px;
  margin-top: 16px;
}

.checklist {
  margin: 10px 0 0;
  padding-left: 20px;
  font-size: 0.9375rem;
  color: var(--ink-body);
}

.checklist li { margin-bottom: 6px; }

/* Footer */
.footer-bar {
  margin-top: 56px;
  padding-top: 18px;
  border-top: 1px solid var(--border);
  font-size: 0.875rem;
  color: var(--ink-secondary);
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  gap: 8px;
}

.print-summary-note {
  font-size: 0.9375rem;
  color: var(--ink-secondary);
}

/* Responsive */
@media (max-width: 1024px) {
  .app-shell { grid-template-columns: 1fr; }
  .sidebar { position: static; height: auto; border-right: 0; border-bottom: 1px solid var(--border); }
  .main-col { padding: 24px 20px 64px; }
  .doc-meta-strip { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .principle-grid, .verdict-grid, .criteria-grid, .two-col, .rule-detail-grid, .playbook-grid, .step-grid {
    grid-template-columns: 1fr;
  }
  .filter-bar { grid-template-columns: 1fr; }
  details.rule-item summary { grid-template-columns: 1fr; gap: 4px; }
}

/* ==========================================================================
   PRINT / PDF STYLESHEET (A4 Portrait, Monochrome Technical Publication)
   ========================================================================== */
@page {
  size: A4 portrait;
  margin: 18mm 16mm 18mm 16mm;
  @bottom-left {
    content: "fdai-log-win Technical Reference Manual";
    font-size: 9pt;
    color: #475569;
  }
  @bottom-right {
    content: "Page " counter(page) " / " counter(pages);
    font-size: 9pt;
    color: #475569;
  }
}

@page :first {
  @bottom-left { content: none; }
  @bottom-right { content: none; }
}

@media print {
  * {
    -webkit-print-color-adjust: exact !important;
    print-color-adjust: exact !important;
  }
  body {
    background: #ffffff !important;
    color: #0f172a !important;
    font-size: 10pt !important;
    line-height: 1.58 !important;
  }
  .sidebar, .util-bar, .no-print { display: none !important; }
  .print-only { display: block !important; }
  .app-shell { display: block !important; }
  .main-col { max-width: 100% !important; padding: 0 !important; margin: 0 !important; }

  /* Print Cover */
  .print-cover {
    display: flex !important;
    flex-direction: column;
    justify-content: space-between;
    min-height: 248mm;
    padding: 18mm 12mm;
    border: 1pt solid #0f172a;
    page-break-after: always;
    break-after: page;
  }
  .print-cover-kicker {
    font-size: 9.5pt;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: #334155;
    font-weight: 700;
  }
  .print-cover h1 {
    font-size: 24pt;
    line-height: 1.25;
    margin: 8mm 0 4mm;
    color: #0f172a;
  }
  .print-cover-sub {
    font-size: 12pt;
    color: #1e293b;
    margin: 0 0 10mm;
  }
  .print-cover-meta {
    width: 100%;
    border-collapse: collapse;
    margin-top: 8mm;
    font-size: 10pt;
  }
  .print-cover-meta th, .print-cover-meta td {
    border: 0.6pt solid #cbd5e1;
    padding: 6pt 9pt;
    text-align: left;
  }
  .print-cover-meta th {
    background: #f4f6f8;
    width: 30%;
    color: #0f172a;
    font-weight: 700;
  }
  .print-cover-foot {
    border-top: 0.6pt solid #cbd5e1;
    padding-top: 6mm;
    font-size: 9pt;
    color: #334155;
  }

  /* Print TOC */
  .print-toc {
    page-break-after: always;
    break-after: page;
    padding-top: 4mm;
  }
  .print-toc h2 {
    font-size: 15pt;
    margin: 0 0 6mm;
    padding-bottom: 3mm;
    border-bottom: 1pt solid #0f172a;
  }
  .print-toc ol {
    list-style: none;
    padding: 0;
    margin: 0 0 8mm;
  }
  .print-toc li {
    display: flex;
    justify-content: space-between;
    padding: 5.5pt 0;
    border-bottom: 0.5pt dotted #cbd5e1;
    font-size: 10.5pt;
  }

  .doc-header { display: none !important; }
  .doc-section {
    margin-top: 0 !important;
    padding-top: 4mm !important;
    border-top: 0 !important;
  }
  .page-break-before { page-break-before: always; break-before: page; }
  h2, h3, h4 { page-break-after: avoid; break-after: avoid; }
  .diagram-figure, .entry-item, .verdict-item, .criteria-item, .scenario-item, .step-card, .release-item, details.rule-item, details.faq-item, tr {
    page-break-inside: avoid;
    break-inside: avoid;
  }
  .diagram-figure { padding: 6pt !important; overflow: visible !important; }
  .manual-svg { min-width: 0 !important; max-width: 100% !important; }
  .cmd-block { font-size: 8.8pt !important; white-space: pre-wrap !important; word-break: break-all !important; }

  body.print-summary-mode #rule-accordion-list { display: none !important; }
  body.print-summary-mode .print-summary-note { display: block !important; font-size: 9.5pt !important; color: #334155 !important; }
}
"#;
