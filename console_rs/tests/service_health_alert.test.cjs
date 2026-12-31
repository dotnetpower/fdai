// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../templates/shared/alert-text.js"), "utf8");
const REF = "scope-0123456789abcdef/resource-group/rg-example/providers/microsoft.compute/virtualmachines/vm-example";

function load(lang) {
  const context = {
    window: { FdaiParts: { tx: (ko, en) => (lang === "en" ? en : ko) } },
    OPS_MONITOR_NAME_TEXT: {},
    OPS_MONITOR_CHECK_TEXT: {},
  };
  vm.runInNewContext(`${SRC}\n;this.read = opsReadAlert; this.affected = opsHealthAffected;`, context);
  // Objects of another context have other prototypes, so compare plain copies.
  return { read: (a) => JSON.parse(JSON.stringify(context.read(a))), affected: (a) => JSON.parse(JSON.stringify(context.affected(a, (t) => t))) };
}

const alert = (type, more = {}) => ({
  category: "service_health_outage",
  title: `Azure Service Health ${type}: Example notice`,
  observation: `Active Azure Service Health ${type} event AAA-1: Example notice\nSubscriptions: Example production, Example test and 3 more\nServices: Virtual Machines\nRegions: Korea Central\nResources: Azure named none`,
  resource: "service-health:scope-0123456789abcdef:abcdef",
  ...more,
});

test("every kind of notice has a title, a sentence and a next step in both languages", () => {
  const { read } = load("ko");
  for (const [type, ko, en] of [
    ["ServiceIssue", "Azure 서비스 장애", "Azure service outage"],
    ["PlannedMaintenance", "Azure 예정 점검", "Azure planned maintenance"],
    ["HealthAdvisory", "Azure 서비스 공지", "Azure service advisory"],
    ["SecurityAdvisory", "Azure 보안 공지", "Azure security advisory"],
    ["Billing", "Azure 청구 안내", "Azure billing notice"],
    ["EmergingIssues", "Azure 서비스 알림", "Azure service notice"],
    ["Active Outage", "Azure 서비스 장애", "Azure service outage"],
  ]) {
    const got = read(alert(type));
    assert.deepEqual(got.title, [`${ko}: Example notice`, `${en}: Example notice`]);
    assert.ok(got.summary.every(Boolean) && got.next.every(Boolean), type);
  }
  assert.equal(read(alert("ServiceIssue", { title: "Azure Service Health Active Outage: Action required: Move" })).title[1], "Azure action required: Move");
});

test("the row names the subscriptions, and an alert of an older version still reads well", () => {
  const { read } = load("ko");
  const got = read(alert("ServiceIssue"));
  assert.deepEqual(got.target, ["Example production, Example test 외 3개", "Example production, Example test and 3 more"]);
  assert.deepEqual(got.facts[0], [["영향받는 서비스", "Affected services"], ["Virtual Machines", "Virtual Machines"]]);
  assert.deepEqual(read(alert("ServiceIssue", { observation: "Active event" })).target, ["Azure 플랫폼", "Azure platform"]);
});

test("the drawer lists subscriptions and resources, and says what Azure did not name", () => {
  const { affected } = load("ko");
  const base = { subscriptions: ["scope-0123456789abcdef"], ended_subscriptions: [], resources: [], resource_count: 0, outside_count: 0 };
  assert.equal(affected(alert("ServiceIssue")), null);
  const none = affected({ affected: { ...base, resource_state: "none" } });
  assert.equal(none.targets[0].ref, "scope-0123456789abcdef");
  assert.match(none.sections[0].text, /알려 주지 않았습니다/);
  assert.match(affected({ affected: { ...base, resource_state: "restricted" } }).sections[0].text, /별도 권한/);
  assert.match(affected({ affected: { ...base, resource_state: "unread" } }).sections[0].text, /불러오지 못했습니다/);
  const listed = affected({ affected: { ...base, event_type: "PlannedMaintenance", resource_state: "listed", resource_count: 4, outside_count: 2, ended_subscriptions: ["scope-fedcba9876543210"],
    resources: [{ ref: REF, done: false, start: "2999-01-02T07:05:00Z", end: "2999-01-02T08:05:00Z" }, { ref: `${REF}2`, done: true }] } });
  assert.equal(listed.sections[0].count, "4개");
  assert.deepEqual(listed.sections[0].list.map((i) => [i.name, i.sub]), [
    ["vm-example", "예정: 2999-01-02T07:05:00Z ~ 2999-01-02T08:05:00Z"], ["vm-example2", "Azure 작업이 끝남"],
  ]);
  assert.match(listed.sections[0].text, /2개가 더 있습니다.*2개가 있습니다/);
  assert.equal(listed.sections[1].list.length, 1);
  // The time of an outage is not a maintenance time.
  const outage = affected({ affected: { ...base, event_type: "ServiceIssue", resource_state: "listed", resource_count: 1, resources: [{ ref: REF, done: false, start: "2026-01-02T07:05:00Z" }] } });
  assert.equal(outage.sections[0].list[0].sub, "");
  const wide = affected({ affected: { ...base, resource_state: "none", subscriptions: Array.from({ length: 50 }, (_, i) => `scope-${String(i).padStart(16, "0")}`) } });
  assert.deepEqual([wide.targets.length, wide.sections[0].list.length], [0, 50]);
});
