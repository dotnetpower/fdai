"use strict";
// English mode on the console screens: whole sentences, never half of one, and Korean restored as it was.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const ROOT = path.join(__dirname, "..");
const HANGUL = /[가-힣]/;
const read = (root, file) => fs.readFileSync(path.join(root, file), "utf8")
  .replace(/^\s*(?:\/\*|<!--) @include: (\S+) (?:\*\/|-->)\s*$/gm, (_, part) => read(root, part));

const PAGE_CATALOG = {
  overview: "overview/scripts/00-overview-i18n.js",
  operations: "operations/scripts/00-i18n-operations.js",
  agents: "agents/scripts/00-i18n.js",
  evidence: "evidence/scripts/00-evidence-i18n.js",
  governance: "governance/scripts/00-i18n-catalog.js",
  settings: "settings/scripts/00-settings-i18n.js",
};

function loadEngine(page, { catalog = true } = {}) {
  const window = {
    location: { search: "" }, addEventListener() {}, setTimeout() {}, requestAnimationFrame() {}, dispatchEvent() {},
    localStorage: { getItem: () => null, setItem() {} },
    document: { documentElement: { lang: "ko", setAttribute() {} }, addEventListener() {}, readyState: "loading" },
    URLSearchParams, WeakMap, Node: {}, Element: function Element() {}, CustomEvent: function CustomEvent() {}, Event: function Event() {}, console,
  };
  window.window = window;
  vm.createContext(window);
  vm.runInContext(read(path.join(ROOT, "templates"), PAGE_CATALOG[page]), window);
  vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n.js"), window);
  if (catalog) vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n-catalog.js"), window);
  return Object.assign(window.fdaiV1I18n, { run: (code) => vm.runInContext(code, window) });
}

const CASES = {
  overview: [
    ["35.3% · 활성 33건 · 추정 연 $32,059", "35.3%, 33 active, estimated $32,059 a year"],
    ["11/25, 점검 1건, 담당자 승인 요청 12건", "11/25, 1 check, 12 approval requests"],
    ["확인·승인 0건", "0 for review or approval"],
  ],
  operations: [
    ["12/18 금 01:00–01:30 (KST) · 총 24건 (자동 점검 22 · 승인 2 · 차단 0)", "Fri 12/18 01:00-01:30 (KST), 24 items (22 automatic, 2 for approval, 0 blocked)"],
    ["workers (서브넷)에서 'Secure transfer 미준수' 항목이 탐지되었습니다. (영향 대상 13건 · Azure Policy 정책 점검 (e71308d3…))", "Found on workers (subnet): 'Not met: Secure transfer' (13 affected targets, Azure Policy check (e71308d3…))"],
    ["+ 컨테이너 반복 재시작 급증 기준 → 5 (관찰 전용 검토 초안)", /^\+ .+ → 5 \(draft to review, observe only\)$/],
    ["사유: 기록 없음", "Reason: No records"],
  ],
  agents: [
    ["정기 점검 일괄 완료 (운영 로그 · 활동 기록 외 2종)", /^Regular checks completed \(.+ and 2 more\)$/],
    ["Forseti 에이전트 아이콘", "Forseti agent icon"],
    ["관찰 전용 (리소스 미변경) · 상관 작업 40단계", "Observe only (no resource changed), 40 linked steps"],
  ],
  evidence: [
    ["운영 이력 #12 → #11 체인 연결 일치 · 누락 0건", "History #12 → #11: chain link matches, 0 missing"],
    ["표시 3 / 로드 50건 · 행 클릭 시 상세 근거", "Showing 3 of 50 loaded, click a row for the evidence"],
  ],
  governance: [
    ["내 환경 1건", "1 in my environment"],
    ["WARA 규칙 비활성(OFF) 1건", "1 WARA rule off"],
  ],
  settings: [
    ["미측정 (2개 서비스 미연결)", "not measured (2 services not connected)"],
    ["마지막 검증: 확인 중", "Last checked: checking"],
  ],
};

for (const [page, cases] of Object.entries(CASES)) {
  test(`${page}: sentences with values are translated as a whole`, () => {
    const i18n = loadEngine(page);
    for (const [ko, en] of cases) {
      const out = i18n.translate(ko);
      if (en instanceof RegExp) assert.match(out, en);
      else assert.equal(out, en);
      assert.doesNotMatch(out, HANGUL);
    }
  });
}

test("a value that was not measured never becomes a number or a certain statement", () => {
  const i18n = loadEngine("agents");
  const out = i18n.translate("월 12/21 00시 구간 (KST): 운영 이력 미측정 (수집된 데이터 없음 · 0건 대체 금지)");
  assert.match(out, /not measured/);
  assert.match(out, /no data collected/);
});

test("before the English catalog has loaded, a script gets the Korean sentence and not half of it", () => {
  const ko = "35.3% · 활성 33건 · 추정 연 $32,059";
  assert.equal(loadEngine("overview", { catalog: false }).translate(ko), ko);
});

test("rules registered first win over the broad page rules", () => {
  const i18n = loadEngine("overview");
  i18n.run('fdaiV1I18n.registerRules([[/^시험 문장 (.+)$/, () => "broad"]])');
  i18n.run('fdaiV1I18n.registerRules([[/^시험 문장 (\\d+)건$/, (_, n) => `whole ${n}`]], true)');
  assert.equal(i18n.translate("시험 문장 3건"), "whole 3");
  assert.equal(i18n.translate("시험 문장 셋"), "broad");
});

test("the screen catalogs hold English only, in ASCII punctuation, with no key twice", () => {
  for (const name of ["05-screen-text-overview-agents-evidence", "06-screen-text-ops-governance-settings", "07-screen-text-integrations"]) {
    const source = fs.readFileSync(path.join(ROOT, `assets/js/i18n-catalog/${name}.js`), "utf8");
    const window = { __FDAI_I18N_CATALOG__: {} };
    vm.runInNewContext(source, { window, Object });
    const entries = Object.entries(window.__FDAI_I18N_CATALOG__);
    assert.ok(entries.length > 100, name);
    for (const [ko, en] of entries) {
      assert.match(ko, HANGUL);
      assert.doesNotMatch(en, /[가-힣\u2013\u2014\u2018\u2019\u201c\u201d\u2026]/, `${name}: ${ko}`);
    }
    const keys = [...source.matchAll(/^  ("(?:[^"\\]|\\.)*"):/gm)].map((m) => m[1]);
    assert.equal(new Set(keys).size, keys.length, `${name} has a repeated key`);
  }
});

// A small DOM, enough for the observer: text nodes, attributes and a queue of mutation records.
function loadWithDom() {
  const frames = [];
  let observer = null;
  class FakeNode {
    constructor(type) { this.nodeType = type; this.parentElement = null; }
    contains(other) { for (let n = other; n; n = n.parentElement) if (n === this) return true; return false; }
  }
  class FakeText extends FakeNode {
    constructor(value) { super(3); this.nodeValue = value; }
  }
  class FakeElement extends FakeNode {
    constructor(...children) { super(1); this.tagName = "DIV"; this.attrs = new Map(); this.children = []; children.forEach((c) => this.append(c)); }
    get childElementCount() { return this.children.filter((c) => c.nodeType === 1).length; }
    append(child) { child.parentElement = this; this.children.push(child); observer?.records.push({ type: "childList", addedNodes: [child] }); }
    getAttribute(name) { return this.attrs.get(name) ?? null; }
    hasAttribute(name) { return this.attrs.has(name); }
    setAttribute(name, value) { this.attrs.set(name, value); }
    closest() { return null; }
  }
  const body = new FakeElement();
  const flat = (n) => [n, ...(n.children || []).flatMap(flat)];
  const document = {
    body, title: "", readyState: "complete", addEventListener() {}, contains: (n) => body.contains(n),
    documentElement: { lang: "ko", setAttribute() {} }, head: { appendChild() {} }, createElement: () => ({}),
    createTreeWalker: (root) => { const all = flat(root); let i = 0; return { currentNode: root, nextNode: () => all[++i] || null }; },
  };
  const window = {
    document, location: { search: "" }, addEventListener() {}, setTimeout() {}, dispatchEvent() {}, console, URLSearchParams,
    requestAnimationFrame: (fn) => frames.push(fn), localStorage: { getItem: () => null, setItem() {} },
    Node: { TEXT_NODE: 3, ELEMENT_NODE: 1 }, NodeFilter: { SHOW_ELEMENT: 1, SHOW_TEXT: 4 }, Element: FakeElement,
    CustomEvent: function CustomEvent() {}, Event: function Event() {},
    MutationObserver: class { constructor(cb) { this.cb = cb; this.records = []; observer = this; } observe() {} disconnect() {} takeRecords() { return this.records.splice(0); } },
  };
  window.window = window;
  vm.createContext(window);
  vm.runInContext(read(path.join(ROOT, "assets"), "js/fdai-console-i18n.js"), window);
  return { i18n: window.fdaiV1I18n, window, body, FakeText, FakeElement, frame: () => frames.splice(0).forEach((fn) => fn()) };
}

test("a sentence left half translated is finished later, and Korean comes back as it was", () => {
  const { i18n, window, body, FakeText } = loadWithDom();
  const ko = "시험 하나 · 시험 둘";
  const node = new FakeText(ko);
  body.append(node);
  i18n.registerCatalog({ "시험 하나": "Test one" });
  i18n.apply("en");
  assert.equal(node.nodeValue, "Test one · 시험 둘");
  window.__FDAI_I18N_CATALOG__ = {};
  i18n.registerCatalog({ "시험 둘": "Test two" });
  i18n.apply("en");
  assert.equal(node.nodeValue, "Test one · Test two");
  i18n.apply("ko");
  assert.equal(node.nodeValue, ko);
});

test("text rendered just before a translation pass is not lost", () => {
  const { i18n, body, FakeText, FakeElement, frame } = loadWithDom();
  i18n.registerCatalog({ "시험 하나": "Test one" });
  i18n.apply("en");
  const late = new FakeText("시험 하나");
  body.append(new FakeElement(late));
  // A page script asks for a pass on another part before the observer has run.
  i18n.apply("en", new FakeElement());
  frame();
  assert.equal(late.nodeValue, "Test one");
});
