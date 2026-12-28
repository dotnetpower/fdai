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
