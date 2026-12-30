// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

"use strict";

// What the pages show right after a person saves an answer or a triage decision, run as shipped.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const read = (file) => fs.readFileSync(path.join(__dirname, "../templates", file), "utf8");
// A top-level function of a page script, up to its closing brace at the same indent.
const fn = (source, name) => {
  const m = source.match(new RegExp(`\\n( *)(?:async )?function ${name}\\([\\s\\S]*?\\n\\1\\}\\n`));
  assert.ok(m, name);
  return m[0];
};
const security = read("operations/scripts/10-code-security-enterprise.js");

test("a saved decision redraws the code security list with the new data", async () => {
  const calls = [];
  const answer = { measurement_status: "measured", data: { issues: [] } };
  const api = vm.runInNewContext(`let csEntRefreshInFlight = false;${fn(security, "refreshCodeSecurityLive")}
    ({ refresh: refreshCodeSecurityLive, busy: () => csEntRefreshInFlight })`, {
    window: {},
    isLiveDataMode: () => true,
    fetch: async () => ({ ok: true, json: async () => answer }),
    hydrateOperationsPanel: (...args) => calls.push(args),
  });
  await api.refresh();
  assert.equal(calls.length, 1);
  assert.equal(calls[0][0], "code-security");
  assert.equal(calls[0][1], answer);
  assert.equal(calls[0][2].fromPulse, true);
  assert.equal(api.busy(), false);
  assert.match(read("operations/scripts/09-probe-summary-for-badges.js"), /function hydrateOperationsPanel\(/);
});

test("the list and the confirmation name the state in words", () => {
  const { label } = vm.runInNewContext(`${fn(security, "csEntTriageLabel")}\n({ label: csEntTriageLabel })`, { csEntT: (ko) => ko });
  assert.equal(label("risk_acceptance_requested"), "위험 수용 요청 · 다른 사람의 승인 대기");
  assert.match(read("operations/scripts/04c-code-security-screen.js"), /text: csEntTriageLabel\(it\.triageState\)/);
  assert.match(security, /csEntTriageLabel\(decision === "accepted_risk" \? "risk_acceptance_requested" : decision\)/);
});

test("no page names the person who answers; the server records the sign-in", () => {
  const dir = path.join(__dirname, "../templates/governance/scripts/rules");
  for (const file of fs.readdirSync(dir)) assert.doesNotMatch(fs.readFileSync(path.join(dir, file), "utf8"), /responder:/, file);
});
