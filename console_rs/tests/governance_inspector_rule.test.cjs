"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const dir = path.join(__dirname, "../templates/governance/scripts");
const rules = fs.readFileSync(path.join(dir, "02-rules.js"), "utf8");
const block = rules.match(/<fdai-inspector-rule> \*\/([\s\S]*?)\/\* <\/fdai-inspector-rule>/)[1];

test("the copy and checklist buttons follow the rule in the detail pane", () => {
  const buttons = { inspRuleCopyJsonBtn: { hidden: false }, inspRuleChecklistBtn: { hidden: false } };
  const api = vm.runInNewContext(`(() => {${block}\nreturn { set: setInspectorRule, get: () => inspectorRuleId };})()`, {
    document: { getElementById: (id) => buttons[id] || null },
  });
  api.set("rule-1");
  assert.equal(api.get(), "rule-1");
  assert.equal(buttons.inspRuleCopyJsonBtn.hidden, false);
  api.set("");
  assert.equal(api.get(), "");
  assert.ok(buttons.inspRuleCopyJsonBtn.hidden && buttons.inspRuleChecklistBtn.hidden);
});

test("every other detail view clears the rule first", () => {
  const cve = fs.readFileSync(path.join(dir, "05-inspect-cve-item.js"), "utf8");
  for (const [source, name] of [[cve, "inspectCveItem"], [cve, "inspectLensItem"], [cve, "inspectPolicyDoc"], [rules, "renderInspectorControl"]]) {
    assert.match(source, new RegExp(`function ${name}\\([^)]*\\) \\{\\n\\s+setInspectorRule\\(""\\);`), name);
  }
});

test("a rule list that reloads behind another tab leaves the detail pane alone", () => {
  const pane = { hidden: true };
  const owns = vm.runInNewContext(`(() => {${block}\nreturn ruleListOwnsInspector;})()`, {
    document: { getElementById: (id) => (id === "govRulesCatalogPane" ? pane : null) },
  });
  assert.equal(owns(), false);
  pane.hidden = false;
  assert.equal(owns(), true);
  assert.match(rules, /if \(ruleListOwnsInspector\(\)\) renderInspectorRule\(currentRule\);/);
  // A rule whose details arrive late is drawn only while the pane still shows that rule.
  const lazy = fs.readFileSync(path.join(dir, "04-clear-doc-preview.js"), "utf8");
  assert.equal(lazy.match(/if \(inspectorRuleId === rule\.id\) renderInspectorRule\(rule\);/g).length, 2);
});
