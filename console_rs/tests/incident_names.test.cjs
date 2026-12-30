// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";
// The dashboard, live monitoring and the incident screen name the same incident the same way.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const read = (rel) => fs.readFileSync(path.join(__dirname, "../templates", rel), "utf8");
const { incidentWords } = new Function(`${read("shared/incident-text.js")}\nreturn { incidentWords };`)();

for (const [recorded, files] of [
  ["One actor gained privilege, removed logs, and read credentials",
    ["overview/scripts/10-finding-drawer.js", "operations/scripts/01-toast-timer.js"]],
  ["Azure Resource Health: unplanned outage",
    ["overview/scripts/10-finding-drawer.js", "operations/scripts/01-toast-timer.js"]],
  ["Elevated container restart rate on monitored workload", ["shared/rule-text.js"]],
]) {
  test(`every screen uses one name for: ${recorded}`, () => {
    const [ko, en] = incidentWords(recorded).title;
    for (const file of files) assert.ok(read(file).includes(`"${ko}"`), `${file} names it differently`);
    for (const file of ["overview/scripts/00-overview-i18n.js", "operations/scripts/00-i18n-operations_parts/part01.js"]) {
      assert.ok(read(file).includes(`"${ko}": "${en}"`), `${file} has another English name`);
    }
  });
}

test("every screen names the resources of one incident the same way", () => {
  const cut = (rel, name) => read(rel).match(new RegExp(`function ${name}\\([\\s\\S]*?\\n( {4}| {6})\\}\\n`))[0];
  const all = new Function("opsTx", "leafResourceName", "liveScopeKey", "liveSay", "hRes", "hCleanParens", "opsEnOf", [
    cut("overview/scripts/10-finding-drawer.js", "ovFindingTargetKo"),
    cut("operations/scripts/17-detail-panels.js", "opsNameAndMore"),
    cut("operations/scripts/17-detail-panels.js", "opsIncidentTarget"),
    cut("operations/scripts/19-live-board.js", "liveIncidentPlace"),
    "return (ref, count) => [ovFindingTargetKo({ affected_resource: ref.split('/').pop(), affected_count: count }), opsIncidentTarget({ rawResource: ref, resourceCount: count }).name, liveIncidentPlace({ resource: ref, affected_resource_count: count })];",
  ].join("\n"))((ko) => ko, (ref) => ref.split("/").pop(), () => "", String, String, String, String);
  const ref = "/subscriptions/s/resourceGroups/rg/providers/Microsoft.Compute/virtualMachineScaleSets/vmss-a";
  assert.deepEqual(all(ref, 1), ["vmss-a", "vmss-a", "vmss-a"]);
  assert.deepEqual(all(ref, 3), ["vmss-a 외 2개", "vmss-a 외 2개", "vmss-a 외 2개"]);
});
