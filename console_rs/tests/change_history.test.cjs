// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The screen "변경 기록": how it counts the missing time and what it proposes to fill.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const script = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/23-change-history.js"), "utf8");
const logic = script.match(/\/\/ <fdai-ops-history-logic>([\s\S]*?)\/\/ <\/fdai-ops-history-logic>/)[1];
const hist = vm.runInNewContext(`(() => {${logic}\nreturn { histDays, histEstimate, histSuggest, histSpanText, histReason, histProgress, histWhat };})()`);

const DAY = 86400000;
const NOW = 1_800_000_000_000;
const same = (actual, expected) => assert.deepEqual(JSON.parse(JSON.stringify(actual)), expected);
const ok = (more = {}) => ({ state: "ok", events_a_day: 2000, rows_a_day: 300, ms_per_request: 800, ...more });
const sub = (more = {}) => ({ id: "s", known: [], missing_ms: { 7: 7 * DAY, 30: 30 * DAY, 90: 90 * DAY }, check: ok(), ...more });

test("a day shows the share of each kind over all subscriptions", () => {
  const days = hist.histDays([sub({ known: [[NOW - DAY, NOW, "live"]] }), sub({ known: [[NOW - DAY, NOW - DAY / 2, "filled"]] })], NOW);
  assert.equal(days.length, 90);
  const { live, late, filled, none } = days[89];
  same([live, late, filled, none], [0.5, 0, 0.25, 0.25]);
  assert.equal(days[0].none, 1);
});

test("the longest period that ends within an hour is proposed", () => {
  assert.equal(hist.histSuggest([sub()]), 90);
  assert.equal(hist.histSuggest([sub({ check: ok({ events_a_day: 15000, ms_per_request: 900 }) })]), 30, "90 days would take more than an hour");
  assert.equal(hist.histSuggest([sub({ check: ok({ events_a_day: 900000 }) })]), 7, "when nothing fits, the shortest one");
});

test("a longer period that adds nothing is not proposed", () => {
  assert.equal(hist.histSuggest([sub({ missing_ms: { 7: 2 * DAY, 30: 2 * DAY, 90: 2 * DAY } })]), 7);
  assert.equal(hist.histSuggest([sub({ missing_ms: { 7: 0, 30: 0, 90: 0 } })]), 0);
  assert.equal(hist.histSuggest([]), 0);
});

test("a subscription without access is counted apart and does not stop the others", () => {
  const e = hist.histEstimate([sub(), sub({ check: { state: "denied", reason: "http_403" } })], 30);
  same([e.subs, e.blocked, e.missingMs, e.blockedMs], [1, 1, 30 * DAY, 30 * DAY]);
  assert.equal(hist.histSuggest([sub({ check: { state: "denied" } })]), 0, "nothing can be filled without access");
});

test("many subscriptions take longer than one, and never less than the largest", () => {
  const one = hist.histEstimate([sub()], 30).seconds;
  assert.equal(hist.histEstimate([sub(), sub()], 30).seconds, one, "two are read side by side");
  assert.ok(Math.abs(hist.histEstimate(Array.from({ length: 40 }, () => sub()), 30).seconds - one * 10) < 1e-6);
});

test("the progress leaves out what can never be filled", () => {
  const p = hist.histProgress([{ progress: { state: "running", total_ms: 100, filled_ms: 40, added: 3, risky: 1 } }, { progress: { state: "denied", total_ms: 900, filled_ms: 0, added: 0 } }, { progress: { state: "failed", total_ms: 900, filled_ms: 0, added: 0 } }, {}]);
  same([p.percent, p.added, p.risky, p.denied, p.all], [40, 3, 1, 1, 3]);
});

test("texts name what happened in both languages", () => {
  const action = () => ["생성·변경", "Created or changed"];
  const type = (t) => (t === "Microsoft.Compute/virtualMachines" ? ["가상 머신", "Virtual machine"] : null);
  same(hist.histWhat({ operation: "Microsoft.Compute/virtualMachines/write", type: "vm" }, action, type), ["가상 머신 생성·변경", "Virtual machine: created or changed"]);
  same(hist.histWhat({ operation: "Microsoft.Resourcehealth/healthevent/Resolved/action", type: "vm" }, action, type), ["Azure 상태: 문제 해결", "Azure health: resolved"]);
  const kinds = (t) => ({ "Microsoft.Network/networkSecurityGroups": ["네트워크 보안 그룹", "Network security group"], group: ["리소스 그룹", "Resource group"] })[t] || null;
  same(hist.histWhat({ operation: "Microsoft.Network/networkSecurityGroups/delete", type: "group" }, () => ["삭제", "Deleted"], kinds), ["네트워크 보안 그룹 삭제", "Network security group: deleted"]);
  assert.match(hist.histReason("http_403")[0], /권한/);
  same(hist.histSpanText(DAY * 3.1), ["3일", "3 days"]);
  same(hist.histSpanText(3600000), ["1시간", "1 hour"]);
});

test("every list item in a detail drawer has the field that the drawer shows as its name", () => {
  const root = path.join(__dirname, "../templates");
  const files = fs.readdirSync(root, { recursive: true }).filter((file) => file.endsWith(".js"));
  assert.ok(files.length > 20, "the scripts of the screens were found");
  // `title` belongs to the rows of a list on a screen, which `ovPanelRows` turns into items. Without that the item is "Unnamed".
  const wrong = files.filter((file) => /\blist: (?!ovPanelRows)[^\n]*?=> \(\{ title:/.test(fs.readFileSync(path.join(root, file), "utf8")));
  assert.deepEqual(wrong, []);
});
