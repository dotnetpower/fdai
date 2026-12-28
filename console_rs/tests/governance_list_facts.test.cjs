// Pure rules of the governance lists (02c-governance-list-facts.js), run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const dir = path.join(__dirname, "../templates/governance/scripts");
const names = [
  "govDocParts", "govDocSummaryKo", "govActionState", "govActionMissing", "govWfStepSummary",
  "govIsPythonId", "govIsPythonVersion", "govIsPythonFile", "govIsScheduleName", "govIsMachineId", "govIsCron", "govLastRequest",
];
const facts = vm.runInNewContext(
  `${fs.readFileSync(path.join(dir, "02c-governance-list-facts.js"), "utf8")}\n;({ ${names.join(", ")} })`
);
const plain = (v) => JSON.parse(JSON.stringify(v));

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
  const enough = { ...action, decided: 50, accuracy: 0.99, min_shadow_days: 14 };
  assert.deepEqual(plain(facts.govActionMissing({ ...enough, shadow_days: 14 })), []);
  assert.deepEqual(plain(facts.govActionMissing({ ...enough, shadow_days: 13 })), ["days"]);
  assert.deepEqual(plain(facts.govActionMissing({ ...enough, shadow_days: null })), ["days"]);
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

test("a Python task is held to the limits of Core before it is sent", () => {
  const all = (name, good, bad) => {
    good.forEach((v) => assert.equal(facts[name](v), true, `${name} ${v}`));
    bad.forEach((v) => assert.equal(facts[name](v), false, `${name} ${v}`));
  };
  all("govIsPythonId", ["disk-check", "a", "gpu.check_2"], ["", "Disk", "2disk", "disk check", "a".repeat(81)]);
  all("govIsPythonVersion", ["1.0.0", "V2"], ["", "1 0", "v".repeat(65)]);
  all("govIsPythonFile", ["main.py", "lib/a-b.py"], ["main.sh", "/main.py", "../main.py", "a//b.py", "-x.py", ".py", "a b.py"]);
  all("govIsScheduleName", ["gpu", "nightly-check-2"], ["ab", "Nightly", "a_b", "a".repeat(81)]);
  all("govIsMachineId", ["scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm1"], [
    "vm1", "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachines/vm1/extensions/x",
    "scope-1/resource-group/rg/providers/microsoft.compute/virtualmachinescalesets/s1",
  ]);
  all("govIsCron", ["30 2 * * *", " 0 9 * * 1-5 ", "*/15 8-18/2 1,15 * 0,7"], [
    "", "* * * *", "60 * * * *", "* 24 * * *", "* * 0 * *", "* * * 13 *", "* * * * 8", "5/2 * * * *", "*/0 * * * *", "9-3 * * * *", "@daily", "* * * jan *",
  ]);
});

test("only a due minute counts as a run that was asked for", () => {
  assert.equal(facts.govLastRequest("2026-01-02T02:30:00+00:00"), "2026-01-02 02:30 UTC");
  assert.equal(facts.govLastRequest("2026-01-02T11:30:00+09:00"), "2026-01-02 02:30 UTC");
  ["2026-01-02T02:30:12.345+00:00", "2026-01-02T02:30:00.25+00:00", null, "", "soon"].forEach((v) => assert.equal(facts.govLastRequest(v), ""));
});
