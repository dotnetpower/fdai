// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Pure helpers of the agent panels: heatmap slots, record coverage, budget form, agent search.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const dir = path.join(__dirname, "../templates/agents/scripts");
const block = (file, tag) => {
  const source = fs.readFileSync(path.join(dir, file), "utf8");
  const found = source.split(`// <${tag}>`)[1]?.split(`// </${tag}>`)[0];
  assert.ok(found, `${tag} block missing in ${file}`);
  return found;
};
const context = vm.createContext({});
vm.runInContext(block("07-schedule-tip-enhance.js", "act-heatmap"), context);
vm.runInContext(block("09-deliberations_parts/part02.js", "delib-budget-form"), context);
vm.runInContext(block("03-render-agents-panel.js", "agent-suggest"), context);
const plain = (value) => JSON.parse(JSON.stringify(value));

// Thursday, 24 December 2026, 15:30 local time.
const now = new Date(2026, 11, 24, 15, 30).getTime();
const at = (day, hour) => new Date(2026, 11, day, hour).getTime();

test("a heatmap slot maps to today or one of the six days before", () => {
  assert.deepEqual(plain(context.actSlotWindow(now, 3, 7)), { fromMs: at(24, 14), toMs: at(24, 16) });
  assert.deepEqual(plain(context.actSlotWindow(now, 4, 0)), { fromMs: at(18, 0), toMs: at(18, 2) });
});

test("hours that have not come yet or precede the first record hold no data", () => {
  const first = at(23, 16);
  const state = (di, si) => context.actSlotState(context.actSlotWindow(now, di, si), now, first);
  assert.equal(state(3, 8), "future");
  assert.equal(state(3, 7), "measured");
  assert.equal(state(2, 7), "before-first");
  assert.equal(state(2, 8), "measured");
  assert.equal(context.actSlotState(context.actSlotWindow(now, 3, 7), now, null), "before-first");
});

test("records of the same weekday one week ago stay off the grid", () => {
  const bucket = (ms, count) => ({ bucket_utc: new Date(ms).toISOString(), count });
  const grid = context.actBucketGrid([bucket(at(24, 14), 5), bucket(at(24, 15), 2), bucket(at(17, 18), 9)], now);
  assert.equal(grid[3][7], 7);
  assert.equal(grid[3][9], 0);
});

test("coverage never presents the loaded records as the total", () => {
  assert.deepEqual(plain(context.actCoverage(120, 1054, 1000)), { loaded: 120, total: 1054, partial: true, canLoadMore: true, max: 1000 });
  assert.equal(context.actCoverage(1000, 1054, 1000).canLoadMore, false);
  assert.equal(context.actCoverage(40, 40, 1000).partial, false);
});

test("saving the deliberation budget without edits keeps the stored limits", () => {
  const stored = { preset: "custom", daily_token_cap: 120000, monthly_token_cap: 1800000, session_token_cap: 18000, emergency_reserve_pct: 20 };
  const untouched = { daily: "120000", monthly: "1800000", reserve: "20" };
  assert.deepEqual(plain(context.delibBudgetFromForm(untouched, stored, { preset: "custom", sessionCap: 18000 })), stored);
  assert.deepEqual(plain(context.delibBudgetFromForm({ daily: "", monthly: "abc", reserve: "" }, stored, { preset: "custom", sessionCap: 0 })), stored);
  assert.equal(context.delibBudgetFromForm({ ...untouched, daily: "50000" }, stored, { preset: "custom" }).daily_token_cap, 50000);
});

test("the agent search suggests agents by name, role or owned object", () => {
  const agents = [
    { name: "Odin", role: "Master Planner", shortRole: "총괄", owns: ["Goal"] },
    { name: "Thor", role: "Executor", shortRole: "실행", owns: ["Action"] }
  ];
  assert.deepEqual(plain(context.agentSuggestions(agents, "tho").map((a) => a.name)), ["Thor"]);
  assert.deepEqual(plain(context.agentSuggestions(agents, "goal").map((a) => a.name)), ["Odin"]);
  assert.equal(context.agentSuggestions(agents, "").length, 2);
});
