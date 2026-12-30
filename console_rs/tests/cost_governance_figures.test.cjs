// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// The sums and words of the cost governance screen: an amount that is not known never reads as zero,
// and a service that rose on several days counts once.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const text = fs.readFileSync(path.join(__dirname, "../templates/overview/scripts/16-cost-governance.js"), "utf8")
  .split("// <ov-cost-figures>")[1].split("// </ov-cost-figures>")[0];
const { ovCostMoney, ovCostChange, ovCostUnusual, ovCostDays } = new Function(`${text}\nreturn { ovCostMoney, ovCostChange, ovCostUnusual, ovCostDays };`)();

test("money shows unknown, tiny and zero amounts differently", () => {
  assert.equal(ovCostMoney(null, "USD"), "");
  assert.equal(ovCostMoney(0, "USD"), "$0.00");
  assert.equal(ovCostMoney(0.001, "USD"), "<$0.01");
  assert.equal(ovCostMoney(1234.5, "USD"), "$1,234.50");
  assert.equal(ovCostMoney(1234.5, "KRW"), "₩1,235");
});

test("a week without an earlier cost is new, not an endless percentage", () => {
  assert.equal(ovCostChange(5, null), null);
  assert.equal(ovCostChange(5, 0).kind, "new");
  assert.equal(ovCostChange(5, 5).kind, "same");
  assert.deepEqual(ovCostChange(15, 10), { diff: 5, kind: "share", pct: 50 });
  assert.deepEqual(ovCostChange(40, 10), { diff: 30, kind: "times", ratio: 4 });
});

test("several days of one service are one entry, and the largest rise comes first", () => {
  const day = (scope, service, on, amount, expected_amount) => ({ scope, service, day: on, amount, expected_amount });
  const found = ovCostUnusual([day("a", "Storage", "2026-11-01", 9, 1), day("a", "Storage", "2026-11-02", 4, 1), day("b", "Storage", "2026-11-02", 30, 10)]);
  assert.deepEqual(found.map((x) => [x.scope, x.days.length, x.rise]), [["b", 1, 20], ["a", 2, 3]]);
  assert.deepEqual(ovCostUnusual(undefined), []);
});

test("a day without a record stays in the chart without an amount", () => {
  const days = ovCostDays([{ day: "2026-11-01", amount: 1 }, { day: "2026-11-03", amount: 2 }]);
  assert.deepEqual(days.map((d) => [d.day, d.amount]), [["2026-11-01", 1], ["2026-11-02", null], ["2026-11-03", 2]]);
});
