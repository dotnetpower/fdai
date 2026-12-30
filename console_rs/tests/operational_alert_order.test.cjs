// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../templates/operations/scripts/08-render-live-alert-quality-ch.js"), "utf8");
const block = SRC.split("// <fdai-op-alert-order>")[1].split("// </fdai-op-alert-order>")[0];
const order = vm.runInNewContext(`${block}\n;orderOperationalAlerts`);

test("no alert is dropped and open critical alerts come first", () => {
  const rows = Array.from({ length: 57 }, (_, i) => ({ id: `h${i}`, state: "open", severity: "high" }));
  rows.unshift({ id: "done", state: "resolved", severity: "critical" });
  rows.push({ id: "crit", state: "open", severity: "critical" });
  const out = order(rows);
  assert.equal(out.length, 59);
  assert.equal(out[0].id, "crit");
  assert.equal(out[1].id, "h0");
  assert.equal(out[58].id, "done");
  assert.doesNotMatch(SRC, /opAlerts\.slice\(/);
});
