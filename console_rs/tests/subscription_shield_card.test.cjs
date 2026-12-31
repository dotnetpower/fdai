// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const SRC = fs.readFileSync(path.join(__dirname, "../assets/js/fdai-subscription-shield-inline.js"), "utf8");

function load(lang) {
  const names = ["tUi", "tShield", "alertTitle", "alertBody", "crossPathCount", "coverageNotes"];
  const code = names.map((name) => {
    const start = SRC.indexOf(`  function ${name}(`);
    assert.notEqual(start, -1, name);
    return SRC.slice(start, SRC.indexOf("\n  }\n", start) + 5);
  }).join("\n");
  const window = { fdaiV1I18n: { t: (ko, en) => (lang === "en" ? en : ko) } };
  return vm.runInNewContext(`${code}\n;({ alertTitle, alertBody, crossPathCount, coverageNotes })`, { window });
}

test("every alert has a readable title in both languages", () => {
  const full = { title_ko: "공격 경로", title_en: "Attack path", body_ko: "본문", body_en: "Body" };
  assert.equal(load("ko").alertTitle(full), "공격 경로");
  assert.equal(load("en").alertTitle(full), "Attack path");
  assert.equal(load("en").alertBody(full), "Body");
  const plain = { title: "Stale subscription" };
  assert.equal(load("ko").alertTitle(plain), "Stale subscription");
  assert.equal(load("ko").alertBody(plain), "");
});

test("the card says what the path search left out", () => {
  const { coverageNotes } = load("ko");
  assert.equal(coverageNotes({}).length, 0);
  assert.equal(coverageNotes({ truncated: true }).length, 1);
  assert.equal(coverageNotes({ truncated: true, unread_role_count: 1, shortened_role_count: 1 }).length, 3);
  const [note] = coverageNotes({ unread_role_count: 3 });
  assert.match(note, /역할 할당 3개/);
  assert.match(load("en").coverageNotes({ unread_role_count: 3 })[0], /3 role assignments/);
});

test("the path count is the total, not the length of the shortened list", () => {
  const { crossPathCount } = load("ko");
  assert.equal(crossPathCount({ cross_subscription_paths: [1, 2], cross_subscription_path_count: 200 }), 200);
  assert.equal(crossPathCount({ cross_subscription_paths: [1, 2] }), 2);
  assert.equal(crossPathCount({}), 0);
});

// Runs the read part of the card with a server that answers when the test says so.
function loadReader(answers) {
  const part = (from, to) => {
    const start = SRC.indexOf(from);
    assert.notEqual(start, -1, from);
    return SRC.slice(start, SRC.indexOf(to, start));
  };
  const asked = [];
  const waiting = [];
  const window = { fdaiIsPanelDisabled: () => false };
  const code = [
    part("  const st = {", "\n  };") + "\n  };",
    "function mountIntoVisiblePanels() {} function syncShieldTabBadge() {} function activeTargetPanelVisible() { return true; }",
    part("  async function refreshAll()", "\n  function activeTargetPanelVisible()"),
    part("  function ensureLoadedWhenVisible()", "\n  function init()"),
    "({ st, refreshAll, ensureLoadedWhenVisible });",
  ].join("\n");
  const fetchJson = (url) => {
    const name = url.replace("/api/v1/subscription-shield/", "");
    asked.push(name);
    return new Promise((resolve) => waiting.push(() => resolve(answers[name] ?? null)));
  };
  const card = vm.runInNewContext(code, { window, fetchJson });
  return { ...card, asked, window, answer: () => waiting.splice(0).forEach((fn) => fn()) };
}

const ANSWERS = {
  overview: { data: { measurement_status: "measured", total_resources: 9, subscriptions: [{ id: "s" }], alert_count: 1 } },
  "choke-points": { data: { measurement_status: "measured", choke_points: [{ node_id: "n" }], choke_point_count: 120 } },
  "inbox-alerts": { data: { measurement_status: "measured", alerts: [{ title: "a" }], alert_count: 900 } },
};

test("the card does not read again while a read is in progress", async () => {
  const card = loadReader(ANSWERS);
  card.ensureLoadedWhenVisible();
  card.ensureLoadedWhenVisible();
  assert.equal(card.asked.length, 6);
  card.answer();
  await new Promise(setImmediate);
  card.ensureLoadedWhenVisible();
  assert.equal(card.asked.length, 6);
});
