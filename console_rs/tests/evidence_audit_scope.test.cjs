/* Audit log: the unfiltered log can be paged to its end, a refresh keeps the loaded pages, totals are
   never the number of loaded rows, and observation records do not read as executed. Pure blocks are
   executed from the template sources; nothing here touches a network or a DOM. */
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const SCRIPTS = path.join(__dirname, "..", "templates/evidence/scripts");
const source = (rel) => fs.readFileSync(path.join(SCRIPTS, rel), "utf8");

function load(rel, tag, names) {
  const block = source(rel).split(`// <${tag}>`)[1]?.split(`// </${tag}>`)[0];
  assert.ok(block, `${rel} must keep the <${tag}> block`);
  const out = vm.runInNewContext(`(() => { ${block}; return { ${names.join(", ")} }; })()`);
  return Object.fromEntries(names.map((n) => [n, (...a) => JSON.parse(JSON.stringify(out[n](...a) ?? null))]));
}

const q = load("07-render-panel-not-measured.js", "audit-query",
  ["auditQueryUrl", "auditPageTotal", "auditPagePaging", "mergeAuditRefresh", "auditIntegrityScope"]);
const c = load("03-draw-table-header.js", "audit-category", ["auditRowInCategory", "auditPhaseStates"]);

test("an unfiltered operator-service page offers the next page and the real total", () => {
  const page = { items: [], next_cursor: "439", summary: { matching_record_count: 463, kpis: { total: 463 } } };
  assert.deepEqual(q.auditPagePaging(page), { next: 439, hasMore: true });
  assert.equal(q.auditPageTotal(page), 463);
  assert.deepEqual(q.auditPagePaging({ next_cursor: null }), { next: null, hasMore: false });
  assert.deepEqual(q.auditPagePaging({ next_before_seq: 12, has_more: true }), { next: 12, hasMore: true });
  assert.equal(q.auditPageTotal({ items: [1, 2, 3] }), null, "loaded rows are not a total");
});

test("every filter, severity included, goes to the server", () => {
  const st = { pageSize: 50, q: " vm ", cat: "shadow", agent: "Heimdall", win: "24h", sev: "critical", corr: "" };
  const url = q.auditQueryUrl(st, "shadow", { beforeSeq: 100 });
  for (const part of ["limit=50", "before_seq=100", "q=vm", "category=shadow", "agent=Heimdall", "window=24h", "severity=critical", "mode=shadow"]) {
    assert.ok(url.includes(part), `${part} in ${url}`);
  }
  assert.equal(q.auditQueryUrl({ cat: "all", agent: "all", win: "all", sev: "all" }, ""), "/api/v1/evidence/audit?limit=25");
});

test("a live refresh keeps the pages that are already loaded", () => {
  const rows = (...s) => s.map((seq) => ({ seq }));
  assert.deepEqual(q.mergeAuditRefresh(rows(9, 8, 7, 6), rows(11, 10, 9)), rows(11, 10, 9, 8, 7, 6));
  assert.equal(q.mergeAuditRefresh(rows(3, 2), rows(11, 10)), null, "a gap means the list starts again");
});

test("integrity wording names the checked range when it is smaller than the log", () => {
  assert.equal(q.auditIntegrityScope({ checked_window: 25, current_record_count: 463 }), "최신 25건 ");
  assert.equal(q.auditIntegrityScope({ checked_window: 10, current_record_count: 10 }), "");
  assert.equal(q.auditIntegrityScope({}), "");
});

test("the shadow chip selects every observation-only record", () => {
  const measured = { cat: "observe", mode: "감시 전용" };
  assert.ok(c.auditRowInCategory(measured, "shadow"));
  assert.ok(c.auditRowInCategory(measured, "observe"));
  assert.ok(!c.auditRowInCategory({ cat: "action", mode: "자동 조치" }, "shadow"));
  assert.ok(!c.auditRowInCategory({ cat: "approval", mode: "감시 전용" }, "observe"));
});

test("an observation-only record never shows execution or independent observation as done", () => {
  const texts = c.auditPhaseStates({ cat: "observe", mode: "감시 전용", recordedPhase: "close" });
  assert.deepEqual(texts.map((t) => t.state), ["none", "none", "none", "current"]);
  assert.equal(texts[1].text, "실행 안 함 (감시 전용)");
  const shadowAction = c.auditPhaseStates({ cat: "action", mode: "감시 전용", recordedPhase: "close" });
  assert.ok(!shadowAction.some((t) => t.state === "done"));
  const executed = c.auditPhaseStates({ cat: "action", mode: "승인 후 조치", recordedPhase: "observe" });
  assert.deepEqual(executed.map((t) => t.state), ["done", "done", "current", "next"]);
});

test("audit links accept both separators", () => {
  const src = source("08-normalize-severity-param.js");
  const fn = src.slice(src.indexOf("function parseDeepLinkItem"), src.indexOf("function resolveTraceSpanIndex"));
  const parse = vm.runInNewContext(`(() => { ${fn}; return parseDeepLinkItem; })()`);
  for (const raw of ["audit-138", "audit:138", "audit-seq-138", "seq:138", "138"]) assert.equal(parse("audit", raw), "138", raw);
  assert.equal(parse("trace", "trace:corr-1"), "corr-1");
  assert.equal(parse("audit", "corr-8a91f"), "corr-8a91f");
});

test("the trace list names its bound and the real number of incidents", () => {
  const t = load("07-render-panel-not-measured.js", "trace-list", ["traceOptionLabel"]);
  const block = source("07-render-panel-not-measured.js").split("// <trace-list>")[1].split("// </trace-list>")[0];
  const f = vm.runInNewContext(`(() => { ${block}; return { traceCountText, traceListNote }; })()`);
  assert.equal(f.traceCountText(100, 520, String), "520개 사건");
  assert.equal(f.traceCountText(16, undefined, String), "최근 16개 사건");
  assert.match(f.traceListNote(100, 520, String), /최근 100개만 표시 · 전체 520개/);
  assert.equal(f.traceListNote(12, 12, String), "");
  assert.equal(t.traceOptionLabel({ label: "장애 등록 · vm-1 (3단계)" }, "12-24 16:30"), "장애 등록 · vm-1 (3단계) · 12-24 16:30");
});

test("new audit and trace strings have an English form", () => {
  const dir = path.join(__dirname, "../templates/evidence/scripts/00-evidence-i18n_parts");
  const code = ["part01.js", "part02.js"].map((f) => fs.readFileSync(path.join(dir, f), "utf8")).join("\n");
  const window = {};
  vm.runInNewContext(code, { window });
  const catalog = window.__FDAI_I18N_DOMAIN_CATALOGS__[0];
  const rules = window.__FDAI_I18N_DOMAIN_RULES__[0];
  const translate = (text) => {
    if (catalog[text]) return catalog[text];
    const rule = rules.find(([re]) => re.test(text));
    return rule ? text.replace(rule[0], rule[1]) : text;
  };
  window.fdaiV1I18n = { t: translate };
  const samples = {
    "실시간 운영 이력 · 현재 50 / 전체 463건": "Live Operational Ledger · 50 / 463 total",
    "실시간 운영 이력 · 현재 50 / 조건 일치 120건 (전체 463건)": "Live Operational Ledger · 50 / 120 matching / 463 total",
    "최근 100개만 표시 · 전체 520개 (이전 사건은 추적 번호로 찾기)": "Showing the latest 100 of 520 (find older ones by trace number)",
    "앞 200 / 전체 640단계": "First 200 of 640 steps",
    "최신 500건 결손 0건": "Newest 500 · 0 gaps",
    "필터링된 감사 로그 최신 5000건 (조건 일치 7,200건 중 일부)(SHA-256 증적 포함)을 CSV로 내보냈습니다.": "Exported the newest 5000 of 7,200 matching audit records as CSV.",
    "필터링된 감사 증적 번들(최신 5000건 (조건 일치 건수 미측정 중 일부) · SHA-256 포함)을 JSON으로 내보냈습니다.": "Exported the newest 5000 of an unmeasured number of matching audit records as JSON.",
    "실행 안 함 (감시 전용)": "Not executed (monitor-only)",
  };
  for (const [ko, en] of Object.entries(samples)) assert.equal(translate(ko), en, ko);
});

test("causal concept pairs and Defender rules read as names", () => {
  const src = source("01-safe-tone_parts/part01.js");
  const block = src.split("// <causal-concepts>")[1].split("// </causal-concepts>")[0];
  const f = vm.runInNewContext(`(() => { ${block}; return hzCausalConcepts; })()`);
  assert.equal(f("cpu_saturation -> traffic_load_surge"), "CPU 포화 → 트래픽 급증");
  assert.equal(f("Two-Layer RCA: memory_pressure → error_rate_spike"), "Two-Layer RCA: 메모리 부족 → 오류율 급증");
  assert.equal(f("(healthy -> degraded)"), "(healthy -> degraded)");
});
