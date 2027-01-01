// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Overview figures and labels: headline totals agree with the rule table, unmeasured data is never
   shown as a value, and category, bucket and link helpers read server data as it is.
   Pure blocks are executed from the template sources; nothing here touches a network or a DOM. */
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");
const { sharedTime } = require("./shared_time.cjs");

const root = path.join(__dirname, "..");
const source = (rel) => fs.readFileSync(path.join(root, rel), "utf8");

function block(rel, tag) {
  const text = source(rel).split(`// <${tag}>`)[1]?.split(`// </${tag}>`)[0];
  assert.ok(text, `${rel} must keep the <${tag}> block`);
  return text;
}

function load(rel, tag, names, globals = {}) {
  return vm.runInNewContext(`(() => { ${block(rel, tag)}; return { ${names.join(", ")} }; })()`, { window: { fdaiTime: sharedTime() }, ...globals });
}

const SCRIPTS = "templates/overview/scripts";

test("outcome headline uses the same totals as the rule table", () => {
  const { ovRuleTotals, ovPctText, ovRuleResult, ovViolatedResources } = load(`${SCRIPTS}/15-operating-outcomes.js`, "ov-rule-totals", ["ovRuleTotals", "ovPctText", "ovRuleResult", "ovViolatedResources"]);
  const t = ovRuleTotals([
    { id: "rule:a", detected: 30, violated: 30, compliant: 0, abstained: 0 },
    { id: "rule:b", detected: 0, violated: 0, compliant: 9, abstained: 32 },
    { id: "control-loop:t0", violated: 0, compliant: 1, abstained: 1 },
    { id: "llm-cost:t0-deterministic-bypass", compliant: 500, violated: 0, abstained: 0 },
    { id: "cost-governance:analytics-run", compliant: 40, violated: 0, abstained: 2 },
  ]);
  assert.equal(t.violated, 30);
  assert.equal(t.checked, 73);
  assert.equal(t.passPct, 25);
  assert.deepEqual([t.rules, t.violatedRules], [3, 1], "a record of finished work is not a rule");

  const undecided = ovRuleTotals([{ id: "rule:c", violated: 0, compliant: 0, abstained: 6 }]);
  assert.equal(undecided.passPct, null);
  assert.equal(ovRuleTotals([]).passPct, null);
  assert.deepEqual([0, 0.02, 25, 99.97, 100, null].map(ovPctText), ["0%", "0.1%", "25%", "99.9%", "100%", ""]);
  assert.deepEqual([{ violated: 1, compliant: 9 }, { compliant: 1, abstained: 5 }, { abstained: 5 }, { id: "llm-cost:t0-deterministic-bypass", compliant: 5 }].map(ovRuleResult),
    ["violated", "passed", "undecided", "record"]);
  const both = [{ violated: 2, violated_resources: ["resource:a/x", "a/y"] }, { violated: 1, violated_resources: ["A/X"] }];
  assert.equal(ovViolatedResources(both), 2, "one resource counts once");
  assert.equal(ovViolatedResources([{ violated: 300, violated_resources: ["a/x"] }]), null, "a cut list gives no total");
});

test("the check chart shows the days without a record", () => {
  const { ovFillDays: fill } = load(`${SCRIPTS}/15-operating-outcomes.js`, "ov-rule-totals", ["ovFillDays"], { Date, Map });
  const day = (label) => ({ label, detected: 3, alerts: 1 });
  const out = fill([day("12/30"), day("01/02")], Date.parse("2027-01-02T09:00:00Z"));
  assert.equal(out.map((s) => s.label).join(), "12/30,12/31,01/01,01/02");
  assert.equal(out[1].detected, 0);
  // In Korea the new year begins nine hours before the UTC one.
  const newYear = fill([day("12/30"), day("01/01")], Date.parse("2026-12-31T18:55:00Z"));
  assert.equal(newYear.map((s) => s.label).join(), "12/30,12/31,01/01");
  const hours = [day("12/30 09:00"), day("12/30 11:00")];
  assert.equal(fill(hours, 0), hours);
});

test("agent profile without call telemetry is not measured and not cleared", () => {
  const fns = load(`${SCRIPTS}/01b-resources.js`, "ov-agent-profile",
    ["ovAgentBehaviorText", "ovAgentNoFindingText", "ovAgentConfidenceLabel", "ovAgentRolloutLabel"]);
  const inventoryOnly = {
    confidence: "abstain",
    behavior: { call_count: 0, max_loop_depth: 0 },
    blind_spots: ["inventory_only_awaiting_log_analytics_delta"],
  };
  assert.match(fns.ovAgentBehaviorText(inventoryOnly, false), /^미측정/);
  assert.match(fns.ovAgentBehaviorText(inventoryOnly, true), /^Not measured/);
  assert.equal(fns.ovAgentNoFindingText(inventoryOnly, false), "미판정");
  const measuredIdle = { confidence: "confirmed", behavior: { call_count: 0, max_loop_depth: 0 }, blind_spots: [] };
  assert.equal(fns.ovAgentBehaviorText(measuredIdle, false), "0호출 · 최대 루프 0회");
  assert.match(fns.ovAgentNoFindingText(measuredIdle, false), /^이상 없음/);
  assert.equal(fns.ovAgentConfidenceLabel("ABSTAIN", false), "판정 보류");
  assert.equal(fns.ovAgentRolloutLabel("shadow", true), "Observe only");
});

test("a category chip lists exactly the server category", () => {
  const { ovMatchesResourceCategory: match } = load(`${SCRIPTS}/01-escape-html.js`, "ov-resource-category", ["ovMatchesResourceCategory"]);
  const actionGroup = { category: "telemetry", type: "monitor.action-group" };
  assert.equal(match(actionGroup, "telemetry"), true);
  assert.equal(match(actionGroup, "monitor"), true);
  assert.equal(match({ category: "other", type: "monitor-ish" }, "telemetry"), false);
  assert.equal(match({ category: "aks", type: "container-app" }, "vm"), false);
  assert.equal(match({ category: "vm", type: "compute.vm" }, "compute.vm"), true);
  assert.equal(match(actionGroup, "all"), true);
});

test("a linked resource is matched exactly and searched by its last segment", () => {
  const { ovFindLinkedResource: find, ovLinkedResourceSearchUrl: url } = load(`${SCRIPTS}/03-fmt-usd.js`, "ov-linked-resource",
    ["ovFindLinkedResource", "ovLinkedResourceSearchUrl"]);
  const id = "scope-a/resource-group/rg/providers/microsoft.compute/virtualmachines/vm-1";
  const items = [{ id: `${id}/extensions/ama`, name: "ama" }, { id, name: "vm-1" }];
  assert.equal(find(items, id.toUpperCase()).id, id);
  assert.equal(find(items, "vm-9"), null);
  assert.equal(find(null, id), null);
  assert.equal(url(id), "/api/v1/overview/resources?limit=50&parts=1&search=vm-1");
  const plain = "/subscriptions/00000000-0000-0000-0000-000000000000/resourceGroups/rg/providers/Microsoft.Compute/virtualMachines/vm-1";
  assert.equal(find(items, plain).id, id);
  assert.equal(find([...items, { id: id.replace("scope-a", "scope-b"), name: "vm-1b" }], plain), null);
});

test("the work list holds open incidents only, the most severe and newest first", () => {
  const { ovOpenIncidents: open, ovPendingApprovals: pending } = load(`${SCRIPTS}/12-dashboard-home.js`, "ov-dash-home", ["ovOpenIncidents", "ovPendingApprovals"]);
  const item = (id, severity, status, at, kind = "incident") => ({ id, raw_severity: severity, raw_status: status, observed_at: at, observation_class: kind });
  const list = open([
    item("old-high", "high", "open", "2026-12-28T01:00:00Z"),
    item("done", "critical", "resolved", "2026-12-28T03:00:00Z"),
    item("unknown", "", "open", "2026-12-28T05:00:00Z"),
    item("new-high", "high", "in_progress", "2026-12-28T02:00:00Z"),
    item("critical", "critical", "open", "2026-12-27T01:00:00Z"),
    item("rule", "critical", "open", "2026-12-28T04:00:00Z", "rule"),
  ]);
  assert.deepEqual([...list].map((o) => o.id), ["critical", "new-high", "old-high", "unknown"]);
  assert.equal(open(undefined).length, 0);
  assert.equal(pending({ hil_pending: 0, hil_requested_total: 9 }), 0);
  assert.equal(pending({ hil_requested_total: 9, hil_timeout_total: 4 }), 5);
  assert.equal(pending({}), null, "an unmeasured queue is not an empty queue");
});

test("the bars add up to every record and follow the visible time range and series", () => {
  const { ovStripBuckets: bars, ovScatterCutMs: cut } = load(`${SCRIPTS}/12-dashboard-home.js`, "ov-dash-home", ["ovStripBuckets", "ovScatterCutMs"]);
  const start = Date.parse("2026-12-28T00:00:00Z");
  const bucket = (hour, values) => ({ bucket_at: new Date(start + hour * 3_600_000).toISOString(), bucket_seconds: 3600, label: `${hour}h`, ...values });
  const data = [
    bucket(-1, { total: 9, auto: 9 }),
    bucket(0, { total: 10, auto: 4, sre: 1, sec: 0, human: 2 }),
    bucket(1, { total: 3, auto: 3 }),
  ];
  const end = start + 1.5 * 3_600_000;
  const all = bars(data, start, end, new Set());
  assert.deepEqual([...all].map((r) => r.total), [10, 3]);
  assert.equal(all[0].parts.find((p) => p.key === "other").count, 3);
  assert.equal(all[1].endMs, end, "a bar ends where the axis ends");
  assert.deepEqual([...bars(data, start, end, new Set(["auto"]))].map((r) => r.total), [6, 0]);
  assert.equal(bars(null, start, end, new Set()).length, 0);

  const points = (n) => Array.from({ length: n }, (_v, i) => ({ source_table: "audit_log", recorded_epoch_ms: 5000 + i }));
  assert.equal(cut(points(1999)), 0);
  assert.equal(cut([{ source_table: "inventory_observation_journal", recorded_epoch_ms: 1 }, ...points(2000)]), 5000);
});

test("advisor codes and times read as words and local time", () => {
  const { advLabel, advLocalTime } = load("assets/js/fdai-advisor-inline.js", "adv-display-labels", ["advLabel", "advLocalTime"]);
  assert.equal(advLabel("commitments"), "사용량 약정");
  assert.equal(advLabel("zero_downtime"), "중단 없음");
  assert.equal(advLabel("brand_new_code"), "brand new code");
  assert.equal(advLocalTime(""), "미측정");
  assert.match(advLocalTime("2026-12-24T09:08:00Z"), /^(?:2026년 )?12월 24일 18:08$/);
});

test("scoped dashboards and edition gates keep their guards", () => {
  const pulse = source(`${SCRIPTS}/08-ov-not-measured-field-ko.js`);
  assert.match(pulse, /!scoped && typeof payload\.azure_resources_total === "number"/);
  assert.match(pulse, /sig && !scoped && typeof payload\.open_incidents === "number"/);
  assert.match(source(`${SCRIPTS}/12-dashboard-home.js`), /ovPanelOff\("hil-queue"\) \? \{ items: \[\] \} : read\("\/api\/v1\/operations\/hil-queue"\)/);
  const drawer = source(`${SCRIPTS}/09-enhance-dashboard-drawer.js`);
  assert.match(source(`${SCRIPTS}/10-finding-drawer.js`), /needsApproval = [^;]*!ovPanelOff\("hil-queue"\)[\s\S]*needsApproval \? fetchDrawerLazyJson\("\/api\/v1\/operations\/hil-queue/);
  assert.doesNotMatch(drawer, /ovBuildItemUrl\("audit", rawRuleId/);
});

test("a resource without a state has its own status and a link opens its panel", () => {
  const panel = source("templates/overview/panels/resources.html");
  assert.match(panel, /data-res-quick="stateless"/);
  assert.match(source(`${SCRIPTS}/06-apply-live-dashboard.js`), /\["all", "live", "stateless", "sre"/);
  assert.match(source(`${SCRIPTS}/01-escape-html.js`), /\["live", "stateless", "sre", "sec", "delayed", "stopped", "moving"\]\.includes\(low\)/);
  assert.match(source(`${SCRIPTS}/06-apply-live-dashboard.js`), /drawer\.onLink\("resources"/);
});

test("the state of a resource is read from its own record and never guessed as healthy", () => {
  const { ovResState } = load(`${SCRIPTS}/01b-resources.js`, "ov-res-state", ["ovResState"]);
  const key = (status, provisioning) => ovResState({ status, axes: { provisioning } }).key;
  assert.equal(key("sre", "마지막 작업 실패"), "failed");
  assert.equal(key("sre", "정상 완료"), "sre");
  assert.equal(key("sec", "정상 완료"), "sec");
  assert.equal(key("live", "정상 완료"), "live");
  assert.equal(key("live", "실행 중"), "live");
  assert.equal(key("live", "Updating"), "moving");
  assert.equal(key("live", "Suspended"), "other");
  assert.equal(key("moving", "PowerState/starting"), "moving");
  assert.equal(key("delayed", "실행 중"), "delayed", "a state that was not read lately is not called normal");
  assert.equal(key("stopped", "정상 완료"), "stopped");
  for (const status of ["", "uncollected", "unknown"]) assert.equal(key(status, "미수집"), "uncollected");
  assert.equal(ovResState(null).key, "uncollected");
  assert.deepEqual(["sre", "sec", "live", "stopped", "uncollected", "stateless"].filter((s) => ovResState({ status: s }).problem), ["sre", "sec"]);
});

test("a late resource names the state that was read last", () => {
  const { ovResLastRead } = load(`${SCRIPTS}/01b-resources.js`, "ov-res-state", ["ovResLastRead"]);
  const read = (provisioning) => ovResLastRead({ status: "delayed", axes: { provisioning } });
  assert.deepEqual([...read("중지됨")], ["중지됨", "Stopped"]);
  assert.deepEqual([...read("deallocating")], ["중지하는 중", "Stopping"]);
  assert.deepEqual([...read("starting")], ["시작 중", "Starting"]);
  assert.deepEqual([...read("실행 중")], ["실행 중", "Running"]);
  assert.deepEqual([...read("마지막 작업 실패")], ["마지막 작업 실패", "Last operation failed"]);
  assert.equal(read("미수집"), null);
});

test("the Azure portal link is built only when the record names the subscription", () => {
  const { ovResPortalUrl: url } = load(`${SCRIPTS}/01b-resources.js`, "ov-res-state", ["ovResPortalUrl"]);
  const id = "scope-1/resource-group/rg-app/providers/microsoft.network/privateendpoints/pe-1";
  const sub = "00000000-0000-0000-0000-000000000001";
  assert.equal(url({ id, subscription_id: sub }), `https://portal.azure.com/#@/resource/subscriptions/${sub}/resourceGroups/rg-app/providers/microsoft.network/privateendpoints/pe-1/overview`);
  assert.equal(url({ id: "scope-1/resource-group/rg-app", subscription_id: sub }), `https://portal.azure.com/#@/resource/subscriptions/${sub}/resourceGroups/rg-app/overview`);
  assert.equal(url({ id }), "");
  assert.equal(url({ id: "scope-1/providers/role-1", subscription_id: sub }), "");
});

test("the detail panel lists only the rules that name this resource", () => {
  const { ovResBrokenRules: broken } = load(`${SCRIPTS}/01b-resources.js`, "ov-res-state", ["ovResBrokenRules"]);
  const rules = [
    { id: "a", violated_resources: ["resource:Scope-1/x/vm-1"] },
    { id: "b", violated_resources: ["resource:scope-1/x/vm-10"] },
    { id: "c" },
  ];
  assert.deepEqual([...broken(rules, "scope-1/x/vm-1")].map((r) => r.id), ["a"]);
  assert.equal(broken(rules, "").length, 0);
  assert.equal(broken(null, "x").length, 0);
});

test("rows that share one model each open their own usage", () => {
  const { ovLlmRowId, ovLlmRowOf } = load(`${SCRIPTS}/14-llm-cost.js`, "fdai-ov-llm-row", ["ovLlmRowId", "ovLlmRowOf"]);
  const models = [
    { tier: "auto", model_key: "m", capability_id: "chat.intent", calls: 58, prompt_tokens: 188083 },
    { tier: "auto", model_key: "m", capability_id: "chat.generation", calls: 51, prompt_tokens: 174914 },
    { tier: "auto", model_key: "m", capability_id: "chat.generation_repair", calls: 1, prompt_tokens: 2635 },
    { tier: "auto", model_key: "m", calls: 3, prompt_tokens: 7 },
  ];
  assert.equal(new Set(models.map(ovLlmRowId)).size, models.length);
  for (const m of models) assert.equal(ovLlmRowOf(models, ovLlmRowId(m)), m);
  assert.equal(ovLlmRowOf(models, "llm:auto:m:gone"), null, "a missing row never shows another one");
  assert.equal(ovLlmRowOf(null, "llm:T0:deterministic-rules"), null);
});

test("a call without a recorded tier is never called T1, and its tokens stay in the trend", () => {
  const { ovLlmTier, ovLlmBucket } = load(`${SCRIPTS}/14-llm-cost.js`, "fdai-ov-llm-row", ["ovLlmTier", "ovLlmBucket"]);
  assert.deepEqual(["T1", "t2", "auto", "", null].map((tier) => ovLlmTier({ tier }).key), ["T1", "T2", "NONE", "NONE", "NONE"]);
  const b = ovLlmBucket({ t1_tokens: 10, t1_invocations: 1, t2_tokens: 5, t2_invocations: 1, untiered_tokens: 379411, untiered_invocations: 110 });
  assert.equal(b.tokens, 379426);
  assert.equal(b.calls, 112);
  assert.equal(ovLlmBucket({}).tokens, 0);
});

test("a call without a price record never costs zero dollars", () => {
  const { ovLlmCostState: state, ovLlmMoney: money } = load(`${SCRIPTS}/14-llm-cost.js`, "fdai-ov-llm-row", ["ovLlmCostState", "ovLlmMoney"]);
  assert.equal(state(null, 0, 110), "unknown");
  assert.equal(state(0, undefined, 110), "unknown", "an older server sends 0 for calls without a price");
  assert.equal(state(0.4, 58, 110), "partial");
  assert.equal(state(0.4, 110, 110), "known");
  assert.equal(state(0, 0, 0), "known", "no call at all costs nothing");
  assert.equal(money(0, false), "$0");
  assert.equal(money(0.0003, false), "$0.01 미만");
  assert.equal(money(0.0003, false, true), "$0.0003");
  assert.equal(money(1234.5, true), "$1,234.50");
});

test("the token chart covers the whole period and puts a call on its day in Seoul", () => {
  const { ovLlmSlots: slots } = load(`${SCRIPTS}/14-llm-cost.js`, "fdai-ov-llm-row", ["ovLlmSlots"], { Date });
  const now = Date.parse("2026-11-04T03:00:00Z");
  const days = slots([{ bucket_at: "2026-11-03T15:00:00Z", untiered_tokens: 7, untiered_invocations: 2, cost_usd: null, priced_invocations: 0 }], "7d", now);
  assert.equal(days.length, 8);
  assert.equal(days.at(-1).tokens, 7);
  assert.equal(days.at(-1).cost, null, "an unknown cost stays unknown");
  assert.equal(days.slice(0, -1).reduce((n, s) => n + s.calls, 0), 0);
  assert.equal(slots([], "24h", now).length, 25);
});

test("unknown cells come last in both sort directions", () => {
  const { ovCompareCells: cmp } = load(`${SCRIPTS}/13-paged-table.js`, "ov-paged-table", ["ovCompareCells"]);
  const sorted = (dir) => [3, null, 20, 1].sort((a, b) => cmp(a, b, dir));
  assert.deepEqual(sorted("ascending"), [1, 3, 20, null]);
  assert.deepEqual(sorted("descending"), [20, 3, 1, null]);
});

test("a failed state is not called a failed deployment, because Azure does not say which operation failed", () => {
  const files = [
    source(`${SCRIPTS}/01b-resources.js`), source(`${SCRIPTS}/06-apply-live-dashboard.js`), source(`${SCRIPTS}/09-enhance-dashboard-drawer.js`),
    fs.readFileSync(path.join(__dirname, "../src/repos/overview/part2_dashboard.rs"), "utf8"),
  ];
  files.forEach((text) => assert.doesNotMatch(text, /배포 실패|배포가 실패|배포에 실패|프로비저닝 실패|다시 배포하세요|deployment failed|deploy again/i));
  assert.match(files[3], /"failed" => "마지막 작업 실패"/);
});

const work = (names) => load(`${SCRIPTS}/12-dashboard-home.js`, "ov-dash-home", names, { Date });
const plain = (value) => JSON.parse(JSON.stringify(value));

test("alerts of one kind are one piece of work, and every alert stays in it", () => {
  const { ovUrgentAlertGroups } = work(["ovUrgentAlertGroups"]);
  const groups = ovUrgentAlertGroups([
    { alert_id: "a", category: "x", title: "Keys read", detected_at: "2026-11-04T01:00:00Z" },
    { alert_id: "b", category: "y", title: "Plan off", detected_at: "2026-11-04T03:00:00Z" },
    { alert_id: "c", category: "x", title: "Keys read", detected_at: "2026-11-04T02:00:00Z" },
  ], (a) => a.title);
  assert.deepEqual(plain(groups.map((g) => [g.title, g.alerts.map((a) => a.alert_id), g.at])), [
    ["Plan off", ["b"], "2026-11-04T03:00:00Z"],
    ["Keys read", ["a", "c"], "2026-11-04T02:00:00Z"],
  ]);
  assert.deepEqual(plain(ovUrgentAlertGroups(null, String)), []);
});

test("approval requests are grouped by the day on which they end, without those that already ended", () => {
  const { ovApprovalDays } = work(["ovApprovalDays"]);
  const now = Date.parse("2026-11-04T03:00:00Z");
  const item = (approval_id, expires_at, more) => ({ approval_id, status: "pending", approval_context: { expires_at }, ...more });
  const days = ovApprovalDays([
    item("tomorrow", "2026-11-05T05:00:00Z"), item("late", "2026-11-04T09:00:00Z"), item("soon", "2026-11-04T05:00:00Z"),
    item("over", "2026-11-04T01:00:00Z"), item("flagged", "2026-11-04T09:00:00Z", { expired: true }),
    item("decided", "2026-11-04T09:00:00Z", { status: "approved" }), item("open", ""),
  ], now, (ms) => new Date(ms).toISOString().slice(0, 10));
  assert.deepEqual(plain(days.map((d) => [d.items.map((i) => i.approval_id), d.today, d.oneTime])), [
    [["late", "soon"], true, false], [["tomorrow"], false, true], [["open"], false, true],
  ]);
  assert.equal(days[0].endMs, Date.parse("2026-11-04T05:00:00Z"), "the earliest end counts");
});

test("only critical rule violations that nobody exempted are work", () => {
  const { ovUrgentRules } = work(["ovUrgentRules"]);
  const words = { PROBLEM: { "r.1": ["door", "sub", ["문", "Door"], ["왜", "Why"], ["할 일", "Do"]] }, REPORTED: [[/^MFA/, "az.mfa", "door", "sub", ["다중 인증", "MFA"], ["왜", "Why"], ["할 일", "Do"]]] };
  const rule = (id, more) => ({ id, severity: "critical", violated: 1, exemption_allowed: true, ...more });
  const rules = ovUrgentRules({
    rules: [rule("r.1", { violated: 2 }), rule("r.exempt"), rule("r.off", { on: false }), rule("r.high", { severity: "high" }), rule("r.ok", { violated: 0 })],
    hits: { "r.1": [{ id: "/A" }, { id: "/b" }], "r.exempt": [{ id: "/c" }] },
    findings: [{ id: "f1", severity: "critical", title: "MFA for owners", count: 1 }, { id: "f2", severity: "critical", title: "MFA for writers", count: 3 }],
  }, [
    { severity: "critical", primary_product_name: "repo · pillow==1.0" }, { severity: "critical", primary_product_name: "repo · pillow==1.0" }, { severity: "high", primary_product_name: "repo · other" },
  ], [{ status: "active", rule_id: "r.1", target_node_id: "/a" }, { status: "active", rule_id: "r.exempt", target_node_id: "/C" }, { status: "expired", rule_id: "r.1", target_node_id: "/b" }], words);
  assert.deepEqual(plain(rules.map((r) => [r.id, r.n])), [["r.1", 1], ["az.mfa", 3], ["pkg:repo", 1]]);
});

test("a check counts as detecting when the server says so, with or without a finding", () => {
  const { ovWatchSummary } = work(["ovWatchSummary"]);
  const { watchStateOf } = vm.runInNewContext(`${source("templates/shared/rule-problems.js")}; ({ watchStateOf })`, {});
  const live = (control_id, watch, evaluation_status = "compliant", more = {}) => ({ control_id, watch, evaluation_status, ...more });
  const watch = ovWatchSummary(["ok", "tune", "part", "found", "found-high", "quiet", "old", "started", "gone"].map((id) => ({ id, priority: id === "found" ? "medium" : "high" })), {
    controls: [
      live("ok", "on"), live("tune", "tune"), live("part", "part", "abstained"), live("found", "on", "violated"), live("found-high", "tune", "violated"),
      live("quiet", "gap"), live("old", "gap", "compliant", { open_high_alerts: 2 }), live("started", "check", "unobserved"),
    ],
  }, watchStateOf);
  assert.deepEqual(plain(watch.n), { ok: 3, hit: 3, check: 1, unknown: 1, off: 2 });
  assert.equal(watch.total, 9);
  assert.equal(watch.detecting, 5, "a finding does not take a check out of the number that detects");
  assert.equal(watch.checking, 1);
  assert.deepEqual(plain(watch.hits.map((c) => c.id)), ["found", "found-high", "old"]);
  assert.deepEqual(plain(watch.off.map((c) => c.id)), ["quiet", "old"], "an old alert does not hide that nothing is seen now");
  assert.equal(watchStateOf(live("ok", "on", "compliant", { open_critical_alerts: 1 })), "hit", "an unchecked critical alert is never shown as fine");
  assert.equal(watchStateOf(live("ok", "on", "compliant", { open_critical_alerts: 0, open_high_alerts: 0 })), "ok");
  assert.equal(watchStateOf({ control_id: "x", operational_state: "active" }), "", "without a verdict the state is unknown");
});

test("recommended changes are grouped by kind, without those whose rules are in the list already", () => {
  const { ovRecommendGroups } = work(["ovRecommendGroups"]);
  const change = (action_type, rule_id, severity) => ({ action_type, rule_id, severity });
  const groups = ovRecommendGroups([
    change("tag", "t.1", "low"), change("tag", "t.2", "low"), change("tls", "https", "critical"),
    change("lock", "listed", "medium"), change("lock", "other", "high"), change("plain", "r", ""),
  ], new Set(["https", "listed"]));
  assert.deepEqual(plain(groups.map((g) => [g.type, g.n, g.severity, [...g.rules.keys()]])), [
    ["lock", 2, "high", ["listed", "other"]], ["tag", 2, "low", ["t.1", "t.2"]], ["plain", 1, "", ["r"]],
  ]);
  assert.deepEqual(plain(ovRecommendGroups(null, new Set())), []);
});

test("the short list keeps a place for every kind and leaves out what can wait", () => {
  const { ovWorkShown } = work(["ovWorkShown"]);
  const row = (kind, key, later) => ({ kind, key, later });
  const all = [row("approval", "today"), ...[1, 2, 3, 4, 5, 6, 7, 8, 9].map((n) => row("alert", `a${n}`)), row("rule", "r1"), row("rule", "r2"), row("approval", "tomorrow", true), row("clean", "clean", true)];
  const keys = (list) => plain(list.map((w) => w.key));
  assert.deepEqual(keys(ovWorkShown(all, "all", false)), ["today", "a1", "a2", "r1"]);
  assert.equal(ovWorkShown(all, "all", true).length, all.length);
  assert.equal(ovWorkShown(all, "alert", false).length, 8);
  assert.deepEqual(keys(ovWorkShown(all.slice(-2), "all", false)), ["tomorrow", "clean"], "what can wait is shown when nothing is due");
});
