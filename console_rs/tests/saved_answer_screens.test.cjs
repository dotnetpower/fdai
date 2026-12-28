"use strict";

// What the pages show right after a person saves an answer or a triage decision, run as shipped.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const read = (file) => fs.readFileSync(path.join(__dirname, "../templates", file), "utf8");
// A top-level function of a page script, up to its closing brace at the same indent.
const fn = (source, name) => {
  const m = source.match(new RegExp(`\\n( *)(?:async )?function ${name}\\([\\s\\S]*?\\n\\1\\}\\n`));
  assert.ok(m, name);
  return m[0];
};
const security = read("operations/scripts/10-code-security-enterprise.js");
const matrix = read("governance/scripts/03-render-framework-matrix.js");

test("a saved decision redraws the code security list with the new data", async () => {
  const calls = [];
  const answer = { measurement_status: "measured", data: { issues: [] } };
  const api = vm.runInNewContext(`let csEntRefreshInFlight = false;${fn(security, "refreshCodeSecurityLive")}
    ({ refresh: refreshCodeSecurityLive, busy: () => csEntRefreshInFlight })`, {
    window: {},
    isLiveDataMode: () => true,
    fetch: async () => ({ ok: true, json: async () => answer }),
    hydrateOperationsPanel: (...args) => calls.push(args),
  });
  await api.refresh();
  assert.equal(calls.length, 1);
  assert.equal(calls[0][0], "code-security");
  assert.equal(calls[0][1], answer);
  assert.equal(calls[0][2].fromPulse, true);
  assert.equal(api.busy(), false);
  assert.match(read("operations/scripts/09-probe-summary-for-badges.js"), /function hydrateOperationsPanel\(/);
});

test("the list and the confirmation name the state in words", () => {
  const { label } = vm.runInNewContext(`${fn(security, "csEntTriageLabel")}\n({ label: csEntTriageLabel })`, { csEntT: (ko) => ko });
  assert.equal(label("risk_acceptance_requested"), "위험 수용 요청 · 다른 사람의 승인 대기");
  assert.match(read("operations/scripts/04-filtered-hil.js"), /text: csEntTriageLabel\(it\.triageState\)/);
  assert.match(security, /csEntTriageLabel\(decision === "accepted_risk" \? "risk_acceptance_requested" : decision\)/);
});

// The framework list with just enough of a page to draw rows.
function frameworkList(count) {
  const el = () => ({ children: [], value: "", setAttribute() {}, appendChild(c) { this.children.push(...(c.isFragment ? c.children : [c])); } });
  const nodes = { govFwTbody: el() };
  const shown = [];
  const sandbox = {
    window: { __govFwPageSize: 25 },
    document: {
      getElementById: (id) => nodes[id] || null,
      createDocumentFragment: () => ({ ...el(), isFragment: true }),
      querySelectorAll: () => [],
      querySelector: () => null,
    },
    FRAMEWORKS: { "fw-waf": { items: Array.from({ length: count }, (_, i) => ({ id: `C-${i + 1}`, title: `T${i + 1}`, cov: "", status: "" })) } },
    mkEl: (_tag, attrs) => ({ ...el(), attrs: attrs || {} }),
    mkStatusInline: () => el(),
    clearEl: (node) => { node.children = []; },
    fwDisplayTitle: (it) => it.title,
    fwDisplayDomain: () => "d",
    govFrameworkTierMatches: () => true,
    govFrameworkCountText: () => "",
    govControlLinkNote: () => "",
    isGovEnglishLocale: () => false,
    loadedLiveFrameworks: new Set(["fw-waf"]),
    renderActiveFilterBar: () => {},
    shown,
  };
  const api = vm.runInNewContext(`
    ${matrix.match(/\n +let govFwShownKey = "";\n/)[0]}
    function renderInspectorControl(fwKey, ctrl) { govFwShownKey = fwKey + ":" + ctrl.id; shown.push(ctrl.id); }
    ${fn(matrix, "renderFrameworkMatrix")}
    ({ draw: renderFrameworkMatrix, show: renderInspectorControl })`, sandbox);
  const rows = () => nodes.govFwTbody.children;
  return { ...api, shown, ids: () => rows().map((r) => r.attrs["data-select-fw-ctrl"]),
    selected: () => rows().filter((r) => /is-selected/.test(r.attrs.className)).map((r) => r.attrs["data-select-fw-ctrl"]) };
}

test("a redraw keeps the control that the detail panel shows", () => {
  const list = frameworkList(5);
  list.draw("fw-waf");
  assert.deepEqual(list.selected(), ["C-1"]);
  list.show("fw-waf", { id: "C-3" });
  list.draw("fw-waf");
  assert.deepEqual(list.selected(), ["C-3"]);
  assert.equal(list.shown.at(-1), "C-3");
});

test("a link to a control opens the page of the list that holds it", () => {
  const list = frameworkList(60);
  list.draw("fw-waf");
  assert.ok(!list.ids().includes("C-40"));
  list.draw("fw-waf", "C-40");
  assert.ok(list.ids().includes("C-40"));
});

test("a link to a control opens the filled detail panel, not an empty drawer", () => {
  const links = read("governance/scripts/10-apply-live-neutral-state.js");
  const start = links.indexOf('if (itemId.startsWith("fw-") && itemId.includes(":"))');
  const branch = links.slice(start, links.indexOf("let rule = findRuleByDeepLink(itemId);", start));
  assert.match(branch, /renderFrameworkMatrix\(fk, cid\)/);
  assert.match(branch, /fdaiOpenInlineInspector\(insp, row \|\| null/);
  // openFloatingDrawer takes the content to show. A row as its argument shows an empty drawer.
  for (const name of fs.readdirSync(path.join(__dirname, "../templates/governance/scripts"))) {
    if (name.endsWith(".js")) assert.doesNotMatch(read(`governance/scripts/${name}`), /fdaiOpenFloatingDrawer\((?:row|triggerEl)\)/, name);
  }
});

test("no page names the person who answers; the server records the sign-in", () => {
  for (const file of ["governance/scripts/02-rules.js", "governance/scripts/04b-security-cve-governance.js"]) {
    assert.doesNotMatch(read(file), /responder:/, file);
  }
});
