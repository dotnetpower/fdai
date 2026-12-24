// Readable text and list rules of the operations screens (16-readable-text.js and shared/rule-text.js), run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/16-readable-text.js"), "utf8");
const shared = fs.readFileSync(path.join(__dirname, "../templates/shared/rule-text.js"), "utf8");
const block = (name, from = source) => {
  const m = from.match(new RegExp(`// <${name}>([\\s\\S]*?)// </${name}>`));
  assert.ok(m, `${name} block exists`);
  return m[1];
};
const NAMES = [
  "opsRuleNameKo", "opsReasonKo", "opsIncidentStateKo", "opsAlertTitleKo", "maskSubscriptionIds", "normalizeAuditItemId",
  "opsRuleTitleKo", "isSecurityBaselineRule", "baselineVersionText", "baselineCompliantText", "groupBaselinesByRule",
  "compareBaselineRows", "compareVulnRiskRows", "matchesOpsScope", "opsPresentFilterOptions", "opsPolicyNameFromTitle", "isHashedResourceName",
  "opsPlanForLite", "opsInspectOnlyTexts", "isHiddenLinkedIncident", "opsUnmetPolicyKo",
];
const code = [block("fdai-rule-text", shared), ...["fdai-ops-readable-text", "fdai-ops-list-logic", "fdai-ops-incident-plan"].map((n) => block(n))].join("\n");
const ops = vm.runInNewContext(`(() => {${code}\nreturn { ${NAMES.join(", ")} };})()`);
const plain = (v) => JSON.parse(JSON.stringify(v));
const SUB = "11111111-2222-3333-4444-555555555555";

test("an audit link uses the form the audit screen opens, and a resource id is not an audit id", () => {
  assert.equal(ops.normalizeAuditItemId("audit-138"), "audit:138");
  assert.equal(ops.normalizeAuditItemId("138"), "audit:138");
  assert.equal(ops.normalizeAuditItemId(`/subscriptions/${SUB}/resourceGroups/rg/providers/x/y`), "");
});

test("a catalog rule has its own name, so two tag rules do not look the same", () => {
  const cost = ops.opsRuleNameKo("rule:object-storage.cost-center-tag.required");
  const owner = ops.opsRuleNameKo("rule:object-storage.owner-tag.required");
  assert.ok(cost && owner && cost !== owner);
  assert.equal(ops.opsRuleNameKo("unknown.rule"), "");
});

test("an open incident is in progress, not a circuit breaker state", () => {
  assert.equal(ops.opsIncidentStateKo("open"), "진행 중");
  assert.equal(ops.opsIncidentStateKo(""), "미측정");
});

test("alert text is translated and hides the full subscription id", () => {
  assert.equal(ops.opsAlertTitleKo("Unauthorized ARM delete detected"), "리소스 삭제 감지 (승인 기록 없음)");
  assert.equal(ops.maskSubscriptionIds(`/subscriptions/${SUB}/x`).includes(SUB), false);
});

test("a resolved incident names its rule", () => {
  assert.match(ops.opsRuleTitleKo("Resolved: object-storage.https-only.required"), /HTTPS.* · 해결됨$/);
});

test("a policy title gives the name and never the id", () => {
  assert.equal(ops.opsPolicyNameFromTitle("Azure Policy NonCompliant: Storage must be private (3 resources)"), "Storage must be private");
  assert.equal(ops.opsPolicyNameFromTitle("Azure Policy NonCompliant: fc9b3da7-8347-4380-8e70-0a0361d8dedd (3 resources)"), "");
  assert.equal(ops.opsUnmetPolicyKo("Linux 기준선 준수"), "Linux 기준선 미준수");
});

test("transport and key rules are security baselines, tags are not", () => {
  assert.equal(ops.isSecurityBaselineRule("rule:object-storage.https-only.required"), true);
  assert.equal(ops.isSecurityBaselineRule("rule:object-storage.owner-tag.required"), false);
});

test("the fallback snapshot name is not a version", () => {
  assert.equal(ops.baselineVersionText("ontology-live"), "미수집");
  assert.equal(ops.baselineVersionText(""), "미수집");
});

test("passed checks are not called compliant resources, and a missing count is not zero", () => {
  assert.equal(ops.baselineCompliantText({ compliant_checks: 20 }).includes("준수 리소스"), false);
  assert.match(ops.baselineCompliantText({}), /미측정/);
});

const row = (rule, res, outcome, time) => ({
  id: `${res}-${rule}`, rawRuleRef: rule, ruleLabel: rule, resourceLeaf: res, outcome, tone: outcome === "violated" ? "sre" : "live",
  label: outcome, ver: "v", time: String(time), timeMs: time, countNum: outcome === "violated" ? 1 : 0, count: "x",
});

test("active baselines list one row per rule", () => {
  const groups = ops.groupBaselinesByRule([row("r1", "a", "violated", 1), row("r1", "b", "compliant", 2), row("r2", "a", "violated", 3)]);
  assert.equal(groups.length, 2);
  assert.match(groups.find((g) => g.ruleLabel === "r1").count, /이탈 1건 · 일치 1건/);
});

test("sorting covers the whole list and follows the direction", () => {
  const rows = [row("r", "b", "violated", 2), row("r", "c", "violated", 3), row("r", "a", "violated", 1)];
  const order = (dir) => [...rows].sort((x, y) => ops.compareBaselineRows(x, y, { key: "time", dir })).map((r) => r.resourceLeaf).join("");
  assert.equal(order("ascending"), "abc");
  assert.equal(order("descending"), "cba");
});

test("a risk list sorts by urgency and time over the whole list", () => {
  const rows = [
    { id: "a", tone: "sre", exposure: "internal", timeMs: 2 },
    { id: "b", tone: "sec", exposure: "exposed", timeMs: 3 },
    { id: "c", tone: "neutral", exposure: "unknown", timeMs: 1 },
  ];
  const order = (key, dir) => [...rows].sort((x, y) => ops.compareVulnRiskRows(x, y, { key, dir })).map((r) => r.id).join("");
  assert.equal(order("tier", "ascending"), "bac");
  assert.equal(order("exp", "ascending"), "bac");
  assert.equal(order("time", "ascending"), "cab");
  assert.equal(order("time", "descending"), "bac");
});

test("a scope filter finds a row by subscription or by resource", () => {
  const values = [SUB, `/subscriptions/${SUB}/resourceGroups/rg/providers/Microsoft.App/containerApps/ca-web`];
  assert.equal(ops.matchesOpsScope("ca-web", values), true);
  assert.equal(ops.matchesOpsScope(SUB, values), true);
  assert.equal(ops.matchesOpsScope("other", values), false);
  assert.equal(ops.matchesOpsScope("", values), true);
});

test("a filter only offers values that exist in the rows", () => {
  assert.deepEqual(plain(ops.opsPresentFilterOptions(["low", "high", "", "high"], { high: "높음", medium: "보통", low: "낮음" })), [["high", "높음"], ["low", "낮음"]]);
});

test("a hashed name is not used to search for a resource", () => {
  assert.equal(ops.isHashedResourceName("scope-49c6c38785e230d1"), true);
  assert.equal(ops.isHashedResourceName("ca-fdai-console-v1"), false);
});

test("Lite plans drop approval wording, and read-only plans promise no rollback", () => {
  const fix = ops.opsPlanForLite({ riskClass: "A3 · 대량 정책 점검 (승인 필수 · 유지보수 창 권장)", rollback: "az vm start", after: ["+ fix"] });
  assert.equal(fix.riskClass, "A3 · 대량 정책 점검 (유지보수 창 권장)");
  assert.equal(fix.rollback, "az vm start");
  assert.equal(ops.opsPlanForLite({ riskClass: "A2 · 적용 (무중단 · 승인 권장)" }).riskClass, "A2 · 적용 (무중단)");
  assert.equal(ops.opsPlanForLite({ riskClass: "A3 · 변경 (승인 필수)" }).riskClass, "A3 · 변경");
  const check = ops.opsPlanForLite({ inspectOnly: true, riskClass: "A3 · 승인 필수 변경", rollback: "스냅샷 자동 복원", after: ["+ 해결"], cliCmd: "az resource show" });
  assert.equal(/승인|자동 복원|해결/.test(JSON.stringify(check)), false);
  assert.equal(check.cliCmd, "az resource show");
});

test("the address moves only when a filter hides the linked incident", () => {
  const a = { id: "INC-1", correlationId: "c1" };
  const b = { id: "INC-2", correlationId: "c2" };
  assert.equal(ops.isHiddenLinkedIncident("INC-1", [a, b], [b]), true);
  assert.equal(ops.isHiddenLinkedIncident("c1", [a, b], [b]), true);
  assert.equal(ops.isHiddenLinkedIncident("INC-2", [a, b], [b]), false);
  assert.equal(ops.isHiddenLinkedIncident("INC-9", [a, b], [b]), false);
  assert.equal(ops.isHiddenLinkedIncident("", [a, b], [b]), false);
});

test("a control that needs setup is not counted as stopped", () => {
  const mm = fs.readFileSync(path.join(__dirname, "../templates/components/mandatory-monitoring.js"), "utf8");
  const { needsSetup, isStopped, causeCounts } = vm.runInNewContext(`(() => {${block("fdai-mandatory-counts", mm)}\nreturn { needsSetup, isStopped, causeCounts };})()`);
  assert.equal(needsSetup("needs_policy_configuration"), true);
  assert.equal(isStopped("needs_policy_configuration"), false);
  assert.equal(isStopped("degraded_telemetry_silence"), true);
  const states = new Map([["a", "needs_policy_configuration"], ["b", "degraded_telemetry_silence"], ["c", "active"]]);
  assert.deepEqual(plain(causeCounts(["a", "b", "c"], states)), { setup: 1, stopped: 1 });
});
