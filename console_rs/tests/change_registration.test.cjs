// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Clock times and freeze rules of the change registration forms, run as shipped.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const read = (name) => fs.readFileSync(path.join(__dirname, "../templates/operations/scripts", name), "utf8");
const screen = read("21-change-screens.js");
const form = read("21b-change-registration.js");
const piece = (from, start, end) => {
  const at = from.indexOf(start);
  const to = from.indexOf(end, at);
  assert.ok(at >= 0 && to > at, start);
  return from.slice(at, to);
};
const load = (zone) => vm.runInNewContext(`(() => { const chgZone = () => ${JSON.stringify(zone)};
  ${piece(form, "function chgZoneMs", "function chgRefusal")}
  ${piece(screen, "const chgScopeKey", "/** Where a window stands")}
  return { chgZoneMs, chgLocal, chgScopeMatches }; })()`);

test("a typed time is a time in the time zone of the page", () => {
  const seoul = load("Asia/Seoul");
  assert.equal(seoul.chgZoneMs("2027-01-05T09:00"), Date.parse("2027-01-05T00:00:00Z"));
  assert.equal(seoul.chgLocal(Date.parse("2027-01-04T15:00:00Z")), "2027-01-05T00:00");
  assert.equal(seoul.chgZoneMs(""), 0);
  const york = load("America/New_York");
  assert.equal(york.chgZoneMs("2027-01-05T09:00"), Date.parse("2027-01-05T14:00:00Z"));
  // Around the change to summer time on 14 March 2027.
  assert.equal(york.chgZoneMs("2027-03-14T01:30"), Date.parse("2027-03-14T06:30:00Z"));
  assert.equal(york.chgZoneMs("2027-03-14T03:30"), Date.parse("2027-03-14T07:30:00Z"));
});

test("a freeze of a group covers the group, and a change of the group touches a freeze in it", () => {
  const { chgScopeMatches } = load("UTC");
  for (const [scope, pattern, hit] of [
    ["sub/rg-a", "sub/rg-a/*", true], ["sub/RG-a/vm-1", "sub/rg-a/*", true], ["sub/rg-a", "sub/rg-a/vm-1/*", true],
    ["sub/rg-ab", "sub/rg-a/*", false], ["sub/rg-a/vm-2", "sub/rg-a/vm-1/*", false], ["anything", "*", true], ["", "sub/rg-a/*", false],
  ]) assert.equal(chgScopeMatches(scope, pattern), hit, `${scope} ${pattern}`);
});

test("every step and refusal has words in both languages", () => {
  const words = vm.runInNewContext(`(() => { ${piece(form, "const CHG_REFUSALS", "/** The open form")} return { CHG_REFUSALS, CHG_DID, CHG_STEPS }; })()`);
  const server = fs.readFileSync(path.join(__dirname, "../src/repos/change_registration.rs"), "utf8");
  const generic = ["change_not_saved", "form_id_invalid", "type_invalid", "risk_invalid", "risk_always_denied", "request_invalid", "window_invalid", "timezone_invalid", "request_unknown", "db_writes_disabled", "alert_mode_invalid"];
  const codes = [...server.matchAll(/\((?:4|5)\d\d, "([a-z_]+)"\)|, "([a-z_]+_length)"\)/g)].map((m) => m[1] || m[2]);
  assert.ok(codes.length > 20);
  for (const code of codes) assert.ok(words.CHG_REFUSALS[code]?.length === 2 || generic.includes(code), code);
  for (const steps of Object.values(words.CHG_STEPS)) for (const step of steps) assert.ok(words.CHG_DID[step.id], step.id);
});
