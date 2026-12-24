/* Overview figures and labels: headline totals agree with the rule table, unmeasured data is never
   shown as a value, and category, bucket and link helpers read server data as it is.
   Pure blocks are executed from the template sources; nothing here touches a network or a DOM. */
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const root = path.join(__dirname, "..");
const source = (rel) => fs.readFileSync(path.join(root, rel), "utf8");

function block(rel, tag) {
  const text = source(rel).split(`// <${tag}>`)[1]?.split(`// </${tag}>`)[0];
  assert.ok(text, `${rel} must keep the <${tag}> block`);
  return text;
}

function load(rel, tag, names, globals = {}) {
  return vm.runInNewContext(`(() => { ${block(rel, tag)}; return { ${names.join(", ")} }; })()`, { ...globals });
}

const SCRIPTS = "templates/overview/scripts";

test("outcome headline uses the same totals as the rule table", () => {
  const { ovRuleTotals, ovBarWidth } = load(`${SCRIPTS}/06-apply-live-dashboard.js`, "ov-rule-totals", ["ovRuleTotals", "ovBarWidth"]);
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
  assert.ok(t.compliantPct < 14, "open violations never read as full compliance");

  const undecided = ovRuleTotals([{ id: "rule:c", violated: 0, compliant: 0, abstained: 6 }]);
  assert.equal(undecided.passPct, null);
  assert.equal(ovRuleTotals([]).compliantPct, null);
  assert.equal(ovBarWidth(0), "0%");
  assert.equal(ovBarWidth(0.5), "4%");
});

test("agent profile without call telemetry is not measured and not cleared", () => {
  const fns = load(`${SCRIPTS}/01-escape-html.js`, "ov-agent-profile",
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
  assert.equal(url(id), "/api/v1/overview/resources?limit=50&search=vm-1");
});

test("time buckets name their width and the window count excludes older records", () => {
  const { ovBucketUnitText: unit, ovBucketAxisLabel: axis, ovWindowAuditText: count } = load(`${SCRIPTS}/05-frac.js`, "ov-time-buckets",
    ["ovBucketUnitText", "ovBucketAxisLabel", "ovWindowAuditText"]);
  assert.deepEqual([1, 180, 14400, 259200, null].map(unit), ["1초", "3분", "4시간", "3일", ""]);
  assert.equal(axis({ label: "12/24 08:43", bucket_seconds: 60 }), "08:43");
  assert.equal(axis({ label: "12/24 08:00", bucket_seconds: 3600 }), "12/24 08:00");
  const now = 1_000_000_000;
  const at = (ago, table = "audit_log") => ({ source_table: table, recorded_epoch_ms: now - ago * 1000 });
  const meta = { window_seconds: 900, window_end_epoch_ms: now - 3_600_000 };
  assert.equal(count([at(10), at(899), at(901), at(5, "inventory_observation_journal")], meta, true, now), "2건");
  assert.equal(count([at(10), at(3700)], meta, false, now), "1건");
  assert.equal(count(Array.from({ length: 2000 }, () => at(1)), meta, true, now), "2,000건 이상");
  assert.equal(count(undefined, meta, true, now), "미측정");
});

test("advisor codes and times read as words and local time", () => {
  const { advLabel, advLocalTime } = load("assets/js/fdai-advisor-inline.js", "adv-display-labels", ["advLabel", "advLocalTime"]);
  assert.equal(advLabel("commitments"), "사용량 약정");
  assert.equal(advLabel("zero_downtime"), "중단 없음");
  assert.equal(advLabel("brand_new_code"), "brand new code");
  assert.equal(advLocalTime(""), "미측정");
  assert.match(advLocalTime("2026-12-24T09:08:00Z"), /^\d{4}-\d\d-\d\d \d\d:\d\d$/);
});

test("scoped dashboards and edition gates keep their guards", () => {
  const pulse = source(`${SCRIPTS}/08-ov-not-measured-field-ko.js`);
  assert.match(pulse, /const valEl = scoped \? null : cards\[0\]/);
  assert.match(pulse, /payload\.open_incidents === "number" && cards\[1\] && !scoped/);
  const drawer = source(`${SCRIPTS}/09-enhance-dashboard-drawer.js`);
  assert.ok(drawer.indexOf('ovPanelOff("hil-queue")') < drawer.indexOf('fetchDrawerLazyJson("/api/v1/operations/hil-queue'));
  assert.ok(drawer.indexOf('ovPanelOff("control-assurance")') < drawer.indexOf('fetchDrawerLazyJson("/api/v1/overview/control-assurance"'));
  assert.doesNotMatch(drawer, /ovBuildItemUrl\("audit", rawRuleId/);
});

test("a resource without a state has its own status and Back reopens the previous one", () => {
  const panel = source("templates/overview/panels/resources.html");
  assert.match(panel, /data-res-quick="stateless"/);
  assert.match(source(`${SCRIPTS}/06-apply-live-dashboard.js`), /\["all", "live", "stateless", "sre"/);
  assert.match(source(`${SCRIPTS}/01-escape-html.js`), /\["live", "stateless", "sre", "sec", "delayed", "stopped"\]\.includes\(low\)/);
  assert.match(source(`${SCRIPTS}/09-enhance-dashboard-drawer.js`), /pendingJumpResource = \{ id: item, ts: Date\.now\(\) \}/);
});
