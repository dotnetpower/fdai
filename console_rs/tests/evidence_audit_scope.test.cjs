// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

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
  // A person is filtered by the account ID. The server refuses an email, so that one filters the loaded rows.
  const id = "11111111-2222-3333-4444-555555555555";
  assert.ok(q.auditQueryUrl({ agent: id }, "").includes(`agent=${id}`));
  assert.ok(!q.auditQueryUrl({ agent: "kim@example.com" }, "").includes("agent="));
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
  const measured = { cat: "observe", mode: "관찰 전용" };
  assert.ok(c.auditRowInCategory(measured, "shadow"));
  assert.ok(c.auditRowInCategory(measured, "observe"));
  assert.ok(!c.auditRowInCategory({ cat: "action", mode: "자동 조치" }, "shadow"));
  assert.ok(!c.auditRowInCategory({ cat: "approval", mode: "관찰 전용" }, "observe"));
});

test("an observation-only record never shows execution or independent observation as done", () => {
  const texts = c.auditPhaseStates({ cat: "observe", mode: "관찰 전용", recordedPhase: "close" });
  assert.deepEqual(texts.map((t) => t.state), ["none", "none", "none", "current"]);
  assert.equal(texts[1].text, "실행 안 함 (관찰 전용)");
  const shadowAction = c.auditPhaseStates({ cat: "action", mode: "관찰 전용", recordedPhase: "close" });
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

test("the trace list names its bound and the real number of cases", () => {
  const code = source("04b-trace-screen.js").match(/getElementById\("evTraceCaseCount"\)\.textContent = ([\s\S]*?);\n/)[1];
  const count = (total, listed, status = "measured") => vm.runInNewContext(code, { status, total, traceCases: { length: listed }, evTx: (ko) => ko, fmtNum: String, evCount: (n) => String(n) });
  assert.equal(count(520, 100), "520건 중 최신 100건");
  assert.match(count(undefined, 16), /^16/);
  assert.equal(count(520, 100, "not-measured"), "");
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
    "실행 안 함 (관찰 전용)": "Not executed (monitor-only)",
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

test("what the four detail drawers tell the chat is of a kind the server accepts", () => {
  const rust = fs.readFileSync(path.join(__dirname, "../../crates/core/fdai-domain-core/src/chat_focus_grounding.rs"), "utf8");
  const files = ["evidence/scripts/03b-audit-drawer.js", "evidence/scripts/04b-trace-screen.js", "evidence/scripts/04c-rca-screen.js", "operations/scripts/03b-incident-screen.js"];
  for (const rel of files) {
    const text = fs.readFileSync(path.join(__dirname, "../templates", rel), "utf8");
    const kinds = [...text.matchAll(/entity_kind: ([^,\n]+)/g)].flatMap((m) => [...m[1].matchAll(/"([a-z_]+)"/g)].map((k) => k[1]));
    assert.ok(kinds.length, `${rel} tells the chat what the item is`);
    // The server empties a kind that it does not know, and the chat then answers without the item.
    for (const kind of kinds) assert.ok(rust.includes(`"${kind}" => `), `${rel}: ${kind}`);
  }
});

test("an Azure policy without a known name is not shown by its id", () => {
  const block = source("01b-record-words.js").match(/    function evRuleText[\s\S]*?\n    }\n/)[0];
  const evRuleText = vm.runInNewContext(`(() => { ${block}; return evRuleText; })()`, {
    AZURE_POLICY_DEF_KO: { "11111111-1111-1111-1111-111111111111": "저장소 암호화" },
    evNameOf: (ko, raw) => ko || raw, evTx: (ko) => ko, opsRuleNameKo: (id) => (id === "storage.public" ? "공개 접근 금지" : ""), opsRuleNameEn: () => "No public access",
  });
  assert.equal(evRuleText("signal.judgment-changed"), "", "a signal is no rule");
  assert.equal(evRuleText("azure-policy.22222222-2222-2222-2222-222222222222"), "Azure Policy 기준");
  assert.equal(evRuleText("azure-policy.11111111-1111-1111-1111-111111111111"), "저장소 암호화");
  assert.equal(evRuleText("storage.public"), "공개 접근 금지");
  assert.equal(evRuleText("other.rule", "이름"), "이름");
  assert.equal(evRuleText(""), "");
});

test("a change before an incident is a candidate to check and never a proven cause", () => {
  const text = source("04c-rca-screen.js");
  const from = text.indexOf("    /** A change of the same resource in the hour before");
  const block = text.slice(from, text.indexOf("    function hydrateRcaFromLive"));
  const run = vm.runInNewContext(`(() => { ${block}; return Object.assign(rcaCaseOf, { by: rcaChangedBy }); })()`, {
    evTx: (ko) => ko, evCount: (n) => String(n), fmtNum: String, evShortTime: (t) => t, incidentWords: () => null, evNameOf: (ko, raw) => ko || raw,
    evFindingName: () => ({}), evIncidentTitle: (t) => t, evRecordProblem: () => "", evRecordTarget: (_ref, short) => short, evResourceState: String,
    incidentStateWords: () => ["조사 중", "Investigating", "human"], parseIsoDateSafe: (t) => (t ? new Date(t) : null), pickEventTimestamp: (t) => t.effective_at,
  });
  const change = { target_ref: "scope-1/vm-1", target_short: "vm-1", change: "설정 변경", changed_by: "kim", at: "2026-12-28T15:30:00Z", source: "azure-resource-graph" };
  const base = { case_id: "INC-1", title: "Outage", opened_at: "2026-12-28T16:00:00Z", causal_gates: [] };
  const found = run({ ...base, changes_before: [change], evidence_citations: [{ source_tag: "사건 전 변경", title: "vm-1 설정 변경" }] }, "2026-12-28T15:30:00Z");
  assert.equal(found.known, false);
  assert.equal(found.badge.text, "원인 미확정");
  assert.equal(found.candidates.length, 1);
  assert.equal(found.candidates[0].verdict, "확인할 후보");
  assert.match(found.candidates[0].missing, /증거는 아직 없습니다/);
  assert.match(found.why, /1건/);
  assert.equal(found.citations.length, 0, "a candidate is no evidence record");
  assert.equal(run({ ...base, changes_before: [{ ...change, source: "fdai.delivery.azure_inventory_observer" }] }, change.at).candidates[0].source, "Azure 변경 기록");
  assert.deepEqual(["kim", "System", "00000000-0000-0000-0000-00000000abcd", ""].map(run.by), ["kim", "Azure 자체 작업", "계정 이름은 모름 (끝자리 abcd)", ""]);
  const byPerson = run({ ...base, changes_before: [{ ...change, changed_by: "00000000-0000-0000-0000-00000000abcd", changed_by_name: "김운영" }] }, change.at).candidates[0];
  assert.deepEqual([run.by(byPerson.by), byPerson.account], ["김운영", "00000000-0000-0000-0000-00000000abcd"], "the drawer shows the name and keeps the account below");
  assert.ok(found.events.some((e) => e.node === "before-0"));
  assert.match(run(base, null).why, /읽지 못해/);
  assert.match(run(base, "").why, /바뀐 기록이 없어/);
  assert.match(run(base, "2026-11-07T00:00:00Z").why, /까지만 있어/);
  assert.match(run(base, "2026-12-28T10:00:00Z").why, /이어진 변경 기록이 없어/, "a quiet day is no gap in the records");
});
