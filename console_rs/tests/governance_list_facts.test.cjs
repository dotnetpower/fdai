// Pure rules of the governance lists (02c-governance-list-facts.js), run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const dir = path.join(__dirname, "../templates/governance/scripts");
const names = [
  "GOV_FW_PAGE_LIMIT", "govFrameworkTotal", "govFrameworkOffsets", "govMergeFrameworkPages", "govFrameworkTierMatches",
  "govRuleViolations", "govBusiestFramework", "govControlLinkNote", "govCvssText", "govFrameworkCountText",
  "govDocParts", "govDocSummaryKo", "govActionState", "govActionMissing", "govWfStepSummary",
];
const facts = vm.runInNewContext(
  `${fs.readFileSync(path.join(dir, "02c-governance-list-facts.js"), "utf8")}\n;({ ${names.join(", ")} })`
);
const plain = (v) => JSON.parse(JSON.stringify(v));
const page = (from, count, total) => ({
  counts: { waf_x: total },
  controls: Array.from({ length: count }, (_, i) => ({ control_id: `C-${from + i}` })),
  interview_queue_summary: { open_high_impact_count: 2, answered_count: 1 },
});

test("every control is reachable: all pages are asked for and joined", () => {
  const first = page(0, 500, 1300);
  assert.equal(facts.govFrameworkTotal(first, "waf-x"), 1300);
  assert.deepEqual(plain(facts.govFrameworkOffsets(1300, 500)), [500, 1000]);
  assert.deepEqual(plain(facts.govFrameworkOffsets(120, 120)), []);
  const merged = facts.govMergeFrameworkPages([first, page(500, 500, 1300), page(1000, 300, 1300)], "waf-x");
  assert.deepEqual([merged.loaded, merged.total, merged.complete], [1300, 1300, true]);
  assert.equal(merged.data.interview_queue_summary.open_high_impact_count, 6);
});

test("a page that failed leaves the list marked as partial", () => {
  const merged = facts.govMergeFrameworkPages([page(0, 500, 900), null], "waf-x");
  assert.deepEqual([merged.loaded, merged.total, merged.complete], [500, 900, false]);
  const fw = { items: merged.data.controls, partial: true, availableTotal: merged.total };
  assert.match(facts.govFrameworkCountText(500, fw), /900건 중 일부만/);
  assert.equal(facts.govFrameworkCountText(3, { items: Array(11).fill({}) }), "기준 3 / 11건");
});

test("a status bar filters exactly the controls it counts", () => {
  const states = ["auto_compliant", "operator_interviewed", "awaiting_evidence", "interview_required", "not_in_scope", ""];
  const kept = (tier) => states.filter((assessmentState) => facts.govFrameworkTierMatches(tier, { assessmentState }));
  assert.deepEqual(kept("compliant"), ["auto_compliant", "operator_interviewed"]);
  assert.deepEqual(kept("awaiting_evidence"), ["awaiting_evidence", ""]);
  assert.deepEqual(kept("interview_required"), ["interview_required"]);
  assert.ok(!kept("in_scope").includes("not_in_scope"));
});

test("an evaluation that decided nothing has no violation count", () => {
  assert.equal(facts.govRuleViolations({ findings_24h: 0, baseline_outcomes: { evaluated: true, violated: 0, compliant: 0, abstained: 4 } }, 0), null);
  assert.equal(facts.govRuleViolations({ baseline_outcomes: { evaluated: true, violated: 0, compliant: 4 } }, null), 0);
  assert.equal(facts.govRuleViolations({ findings_24h: 3 }, null), 3);
  assert.equal(facts.govRuleViolations({}, null), null);
});

test("the out-of-scope shortcut opens the framework that holds the rows", () => {
  const fws = [{ key: "mcsb", not_in_scope: 1 }, { key: "msrc", not_in_scope: 380 }, { key: "caf" }];
  assert.equal(facts.govBusiestFramework(fws, "not_in_scope").key, "msrc");
  assert.equal(facts.govBusiestFramework([], "not_in_scope"), null);
});

test("an automatic result is not called a manual review, and a missing score is not 0.0", () => {
  assert.match(facts.govControlLinkNote({ assessmentState: "auto_violated" }), /자동 관측/);
  assert.equal(facts.govControlLinkNote({ assessmentState: "interview_required" }), "수동 검토");
  assert.equal(facts.govCvssText(0), "CVSS 미측정");
  assert.equal(facts.govCvssText(null), "CVSS 미측정");
  assert.equal(facts.govCvssText(7.25), "CVSS 7.3");
});

test("a document excerpt is split into the rule, the action and the signals", () => {
  const parts = plain(facts.govDocParts("A cache MUST span\ntwo zones.\nremediate.enable-zone-redundancy\nMove it to a zone.\nresource.configuration.observed\nproperty.cache.zones"));
  assert.equal(parts.rule, "A cache MUST span two zones.");
  assert.equal(parts.action, "remediate.enable-zone-redundancy");
  assert.equal(parts.actionText, "Move it to a zone.");
  assert.deepEqual(parts.signals, ["resource.configuration.observed", "property.cache.zones"]);
  assert.equal(facts.govDocSummaryKo({ resource: "캐시" }).length, 1, "no action is claimed when the document names none");
});

test("an action is ready only when Core says so, and unknown when Core did not report it", () => {
  const action = { mode: "shadow", executable: true, ready: false, decided: 12, min_shadow_samples: 50, accuracy: 0.92, min_accuracy: 0.99 };
  assert.equal(facts.govActionState(undefined), "unknown");
  assert.equal(facts.govActionState(action), "watch");
  assert.equal(facts.govActionState({ ...action, ready: true }), "ready");
  assert.equal(facts.govActionState({ ...action, executable: false }), "unsupported");
  assert.equal(facts.govActionState({ ...action, mode: "enforce", executable: false }), "on");
  assert.deepEqual(plain(facts.govActionMissing(action)), ["samples", "accuracy"]);
  assert.deepEqual(plain(facts.govActionMissing({ ...action, decided: 50, accuracy: 0.99 })), []);
  assert.deepEqual(plain(facts.govActionMissing({ ...action, executable: false, decided: 0, min_shadow_samples: 0, accuracy: 1 })), ["executor", "accuracy"]);
});

test("an approval step names the approvals and the time it waits", () => {
  const step = { kind: "approval", quorum: 2, timeoutSeconds: 3600, role: "owner" };
  assert.match(facts.govWfStepSummary(step, false), /2명이 60분 안에/);
  assert.match(facts.govWfStepSummary(step, true), /^2 approvals from the owner role are needed within 60 minutes/);
  assert.match(facts.govWfStepSummary({ kind: "action", action: "X" }, true), /no resource is changed now/);
});

test("lineage tabs keep the sidebar open and the item text on the first tab", () => {
  const explore = fs.readFileSync(path.join(dir, "06-load-live-ontology-explore.js"), "utf8");
  assert.match(explore, /applyingGovernanceUrlState = true;\s+try \{\s+window\.FdaiUrlState\.set\(\{ lin_tab/);
  assert.match(explore, /nodeSelected && liveLineageActiveTab === "transform"/);
});

test("the list facts are part of the page and are used where the lists are built", () => {
  const html = fs.readFileSync(path.join(dir, "../../governance.html"), "utf8");
  assert.ok(html.indexOf("02c-governance-list-facts.js") < html.indexOf("03-render-framework-matrix.js"));
  const loader = fs.readFileSync(path.join(dir, "04-clear-doc-preview.js"), "utf8");
  assert.ok(loader.includes("govMergeFrameworkPages([first, ...rest.map(pageData)], apiKey)"));
  const url = fs.readFileSync(path.join(dir, "11-handle-live-pulse.js"), "utf8");
  assert.ok(url.includes("ensureLiveRulesQuery()"), "filters from a link reload the list");
});
