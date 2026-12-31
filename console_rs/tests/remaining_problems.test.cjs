// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/08h-remaining-problems.js"), "utf8");
let opened = null;
const context = {
  window: { FdaiParts: { drawer: { open: (view) => { opened = view; } }, state: (kind, text) => ({ kind, ...text }), failure: () => "failed", loading: () => "loading" } },
  opsTx: (ko) => ko, opsPair: ([ko]) => ko, aqList: (items) => items || [], aqSeverity: (s) => s, iconForResourceType: () => "icon",
  formatEventClockWithDate: (at) => String(at),
  aqReadAlertRow: (al) => ({ al, id: al.alert_id, state: al.state, severity: al.severity, title: al.title, target: "", reading: {} }),
};
vm.runInNewContext(`${SRC}\n;this.rows = (got) => { aqRemain = got; return aqRemainRows(); }; this.open = openShieldFinding;`, context);

const finding = (place, more) => ({
  alert_id: "k", state: "open", severity: "critical", title: "Reachable", resource: "/subscriptions/s",
  finding: { title: ["닿을 수 있음", "Reachable"], place: [place, place], what: ["설명", "What"], next: ["막으세요.", "Block it."], state_read: true, last_seen: "2027-01-01T00:00:00Z", ...more },
});

test("the list holds what the summary counted and says how many are left", () => {
  const all = [{ alert_id: "a", state: "resolved" }, finding("구독 전체"), { alert_id: "b", state: "open" }];
  const { rows, said } = context.rows({ at: 9, gone: 1, items: all });
  assert.deepEqual([...rows].map((row) => row.id), ["k", "b", "a"], "what is solved comes last");
  assert.match(said, /9000 요약에 센 4건 중 2건 남음/);
  assert.match(context.rows({ at: 9, gone: 0, items: [finding("구독 전체")] }).said, /요약에 센 1건$/);
  assert.match(context.rows({ at: null, items: [] }).blank.title, /아직 하루 요약이 없습니다/);
});

test("a finding on a managed identity names the identity and its subscription", () => {
  const row = (al) => context.rows({ at: 9, items: [al] }).rows[0];
  context.open(row(finding("id-app", { is_identity: true })));
  assert.equal(opened.targets[0].name, "id-app");
  assert.equal(opened.targets[0].ref, undefined, "the subscription must not take its place");
  assert.deepEqual([...opened.where], ["/subscriptions/s"]);
  context.open(row(finding("구독 전체")));
  assert.deepEqual([opened.targets[0].ref, opened.where], ["/subscriptions/s", undefined]);
});
