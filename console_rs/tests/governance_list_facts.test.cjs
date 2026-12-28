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
  "govIsPythonId", "govIsPythonVersion", "govIsPythonFile", "govIsScheduleName", "govIsMachineId", "govIsCron", "govLastRequest",
  "govRuleCoverageText", "govRuleModeKo", "govFrameworkBar", "govInterviewVerdict",
  "govRuleActFromUrl", "govCveDetectedFromUrl", "govNoDetectedText",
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
  const states = ["auto_compliant", "awaiting_evidence", "interview_required", "not_in_scope", ""];
  const kept = (tier) => states.filter((assessmentState) => facts.govFrameworkTierMatches(tier, { assessmentState }));
  assert.deepEqual(kept("compliant"), ["auto_compliant"]);
  assert.deepEqual(kept("awaiting_evidence"), ["awaiting_evidence", ""]);
  assert.deepEqual(kept("interview_required"), ["interview_required"]);
  assert.ok(!kept("in_scope").includes("not_in_scope"));
});

test("an answer counts as met only when it says so", () => {
  const answered = (satisfaction) => ({ assessmentState: "operator_interviewed", satisfaction });
  assert.ok(facts.govFrameworkTierMatches("compliant", answered("satisfied")));
  for (const verdict of ["violated", "mitigated", "unverified", "not_applicable", "unknown"]) {
    assert.ok(!facts.govFrameworkTierMatches("compliant", answered(verdict)), verdict);
    assert.ok(facts.govFrameworkTierMatches("interview_open", answered(verdict)), verdict);
  }
  assert.deepEqual(
    plain(facts.govFrameworkBar({
      auto_compliant: 2, operator_interviewed: 5, interview_satisfied: 1, interview_not_applicable: 1,
      interview_required: 4, awaiting_evidence: 3, not_in_scope: 6,
    })),
    { compliant: 3, pending: 10, inactive: 7 }
  );
  assert.equal(facts.govInterviewVerdict("violated", false).tone, "sec");
  assert.match(facts.govInterviewVerdict("unknown", false).status, /미판정/);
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

test("the list facts are part of the page and are used where the lists are built", () => {
  const html = fs.readFileSync(path.join(dir, "../../governance.html"), "utf8");
  assert.ok(html.indexOf("02c-governance-list-facts.js") < html.indexOf("03-render-framework-matrix.js"));
  const loader = fs.readFileSync(path.join(dir, "04-clear-doc-preview.js"), "utf8");
  assert.ok(loader.includes("govMergeFrameworkPages([first, ...rest.map(pageData)], apiKey)"));
  const url = fs.readFileSync(path.join(dir, "11-handle-live-pulse.js"), "utf8");
  assert.ok(url.includes("ensureLiveRulesQuery()"), "filters from a link reload the list");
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

test("the rules page says how many rules are really evaluated, only from counts it received", () => {
  const counts = { total: 1200, evaluated_count: 90, no_evaluator_count: 1100, input_not_collected_count: 10 };
  assert.equal(facts.govRuleCoverageText(counts, false),
    "규칙 1,200건 중 FDAI가 평가하는 규칙은 90건입니다. 1,100건은 참고용이라 평가하지 않습니다. 10건은 필요한 값을 수집하지 않아 판정하지 못합니다.");
  assert.equal(facts.govRuleCoverageText(counts, true),
    "FDAI evaluates 90 of 1,200 rules. 1,100 are for reference only and are not evaluated. 10 cannot be judged because their input is not collected.");
  assert.doesNotMatch(facts.govRuleCoverageText({ ...counts, input_not_collected_count: 0 }, true), /cannot be judged/);
  const measured = { ...counts, evaluated_count: 85, with_result_count: 40 };
  assert.equal(facts.govRuleCoverageText(measured, false),
    "규칙 1,200건 중 FDAI가 평가하는 규칙은 85건입니다. 그중 최근 결과가 있는 규칙은 40건입니다. 1,100건은 참고용이라 평가하지 않습니다. 5건은 꺼져 있습니다. 10건은 필요한 값을 수집하지 않아 판정하지 못합니다.");
  assert.match(facts.govRuleCoverageText(measured, true), /85 of 1,200 rules\. 40 of them have a recent result\. .* 5 are turned off\./);
  assert.equal(facts.govRuleCoverageText({ total: 64 }, false), "");
  assert.equal(facts.govRuleCoverageText(undefined, false), "");
});

test("the rules page names the findings that its list does not hold", () => {
  const counts = { total: 1200, evaluated_count: 90, no_evaluator_count: 1100, input_not_collected_count: 0, detected_outside_catalog_count: 113 };
  assert.match(facts.govRuleCoverageText(counts, false), /이 목록에 없는 Azure Policy · Defender 규칙 113건에서도 탐지 결과가 있습니다\.$/);
  assert.match(facts.govRuleCoverageText(counts, true), /report findings for 113 rules that are not in this list\.$/);
  assert.doesNotMatch(facts.govRuleCoverageText({ ...counts, detected_outside_catalog_count: 0 }, false), /목록에 없는/);
});

test("a plain link opens what was detected, and a link that names a target never hides it", () => {
  const act = (query) => facts.govRuleActFromUrl(Object.fromEntries(new URLSearchParams(query)));
  ["", "framework=rules-all", "page=2"].forEach((q) => assert.equal(act(q), "detected", q));
  ["q=tls", "sev=high", "cat=security", "src=x", "mode=enforce", "shield_family=a", "item=r1", "framework=rules-security", "act=all"]
    .forEach((q) => assert.equal(act(q), "all", q));
  assert.equal(act("act=enabled&q=tls"), "enabled");
  const cve = (query) => facts.govCveDetectedFromUrl(Object.fromEntries(new URLSearchParams(query)));
  ["", "framework=sec-cves", "sec_rt=1&sec_sev=high"].forEach((q) => assert.equal(cve(q), true, q));
  ["sec_rt=0", "sec_q=CVE-2026-1", "sec_exp=exploited", "sec_sev=high", "item=CVE-2026-1"].forEach((q) => assert.equal(cve(q), false, q));
});

test("an empty list of detected rules says whether anything was evaluated", () => {
  assert.equal(facts.govNoDetectedText(64, false), "평가 결과가 있는 규칙 64건에서 위반이 탐지되지 않았습니다.");
  assert.equal(facts.govNoDetectedText(0, false), "아직 평가 결과가 있는 규칙이 없습니다.");
  assert.equal(facts.govNoDetectedText(null, false), "미측정 상태입니다.");
});

test("a rule never shows a mode that it cannot reach", () => {
  assert.equal(facts.govRuleModeKo({ enabled: true, detectOnly: true }, "승인 후 적용"), "탐지만 함");
  assert.equal(facts.govRuleModeKo({ enabled: false, detectOnly: true }, "비활성"), "비활성");
  assert.equal(facts.govRuleModeKo({ enabled: true, detectOnly: true, inputNotCollected: true }, "승인 후 적용"), "판정하지 못함");
  assert.equal(facts.govRuleModeKo({ enabled: true }, "승인 후 적용"), "승인 후 적용");
});
