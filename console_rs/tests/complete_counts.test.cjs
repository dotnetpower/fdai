// Screens that list the first rows only still count everything, and a rule that FDAI cannot evaluate is off.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (rel) => fs.readFileSync(path.join(__dirname, "..", rel), "utf8");
const HANGUL = /[가-힣]/;

function functionSource(src, name) {
  const start = src.indexOf(`function ${name}(`);
  assert.ok(start >= 0, `${name} exists`);
  let depth = 0;
  for (let i = src.indexOf(") {", start) + 2; i < src.length; i += 1) {
    if (src[i] === "{") depth += 1;
    else if (src[i] === "}" && (depth -= 1) === 0) return src.slice(start, i + 1);
  }
  throw new Error(`unterminated ${name}`);
}

const MAP = read("assets/js/threat-map/02-engine-and-ui.js");
function threatMap(lang, st) {
  const opened = [];
  const names = ["countOf", "isSevere", "detectionRow", "regionsOf", "tmListTitle", "linkExposure", "openKpiSidebar", "openHubInspector"];
  const map = vm.runInNewContext(`${names.map((n) => functionSource(MAP, n)).join("\n")};({ openKpiSidebar, openHubInspector })`, {
    st, tUi: (ko, en) => (lang === "en" ? en : ko),
    openDetailInspector: (title, sub, rows, summary, at, options) => opened.push({ title, rows, summary, options }),
    tmHubName: (n) => n, tmTimeWithZone: () => "now", tmVectorLabel: (v) => v, tmTarget: () => ({ name: "vm-1" }),
    tmSeverity: (s) => s, tmSeverityTone: () => "sec", tmActionLabel: () => "", getDisplayHubs: () => [],
  });
  return { ...map, opened };
}
const hub = { code: "KRC", name: "Korea Central", findingCount: 300, highRiskCount: 120, resourceCount: 10, resources: [], sub: "" };
const live = () => ({
  simulationOn: false, liveMeasured: true, countRegionsFromEvents: false, observedHubs: [hub], activeArcs: [],
  liveEvents: Array.from({ length: 80 }, (_, i) => ({ id: `e${i}`, hubCode: "KRC", hubName: "Korea Central", severity: "high", state: "open" })),
  tierCounts: { T0: 0, T1: 0, T2: 0 }, totalAttacks: 320, resolvedCount: 20, highRiskCount: 130, criticalCount: 30, highRiskResolvedCount: 10,
});

test("the threat map counts what it does not list", () => {
  for (const lang of ["ko", "en"]) {
    const map = threatMap(lang, live());
    map.openKpiSidebar("total");
    map.openKpiSidebar("highrisk");
    map.openHubInspector(hub);
    const [total, severe, region] = map.opened;
    const numbers = (panel) => Array.from(panel.rows, (row) => parseInt(String(row[1]).replace(/\D/g, ""), 10));
    assert.deepEqual(numbers(total).slice(0, 3), [300, 20, 130]);
    assert.match(total.rows[4][1], /Korea Central 300/);
    assert.deepEqual(numbers(severe).slice(0, 2), [30, 100]);
    assert.match(severe.summary, /130.*120/);
    assert.match(region.summary, /300.*300/);
    assert.equal(numbers(region)[2], 120);
    assert.match(total.options.itemsTitle, lang === "en" ? /\(8 of 320\)$/ : /\(320건 중 8건\)$/);
    if (lang === "en") assert.doesNotMatch(JSON.stringify(map.opened), HANGUL);
  }
});

test("a rule that only Azure evaluates is never shown as active, whatever its severity", () => {
  const src = read("templates/governance/scripts/02-rules.js");
  const facts = read("templates/governance/scripts/02c-governance-list-facts.js");
  const normalize = vm.runInNewContext(`${facts};${functionSource(src, "normalizeRuleActivation")};normalizeRuleActivation`, {
    normalizeSeverityLabel: (s) => s, isMandatorySeverity: (s) => s === "높음", hMode: (m) => m,
  });
  const state = (rule) => {
    const out = normalize(rule) || rule;
    return [out.mandatoryActive, out.enabled, out.mode];
  };
  assert.deepEqual(state({ severity: "높음", origin: "collected", enabled: true, evaluatorAvailable: false }), [false, false, "Disabled"]);
  assert.deepEqual(state({ severity: "높음", origin: "active", evaluatorAvailable: true }), [true, true, "Enforce"]);
  assert.deepEqual(state({ severity: "보통", origin: "active", evaluatorAvailable: true }), [false, true, "Enforce"]);
});
