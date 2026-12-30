// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const src = fs.readFileSync(path.join(__dirname, "..", "assets/js/fdai-advisor-inline.js"), "utf8");
const block = src.slice(src.indexOf("function retirementLabel"), src.indexOf("// </adv-display-labels>"));
const retirementLabel = new Function(`${block}; return retirementLabel;`)();

test("a retirement date in the past is shown as overdue, not as a negative countdown", () => {
  assert.equal(retirementLabel(16), "은퇴 D-16");
  assert.equal(retirementLabel(0), "오늘 지원 종료");
  assert.equal(retirementLabel(-9), "지원 종료 9일 지남");
  assert.ok(!src.includes("D-${r.retirement_days_left}"));
});
