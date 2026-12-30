// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/**
 * The operator console shows measured records only. This test fails if the Live/Sample switch or
 * one of the former sample records returns to a shipped page. The component pages may keep
 * specimens, and the threat map keeps its specimen hubs for those pages.
 */
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const ROOT = path.join(__dirname, "..");
const SPECIMEN_PAGES = /components|threat-map/;
const CATALOGS = /i18n/;

function sources(dir) {
  return fs.readdirSync(path.join(ROOT, dir), { withFileTypes: true }).flatMap((entry) => {
    const file = path.join(dir, entry.name);
    if (entry.isDirectory()) return sources(file);
    return /\.(js|html)$/.test(entry.name) ? [file] : [];
  });
}

const shipped = ["templates", "assets/js"]
  .flatMap(sources)
  .filter((file) => !SPECIMEN_PAGES.test(file) && !CATALOGS.test(file))
  .map((file) => ({ file, text: fs.readFileSync(path.join(ROOT, file), "utf8") }));

function filesWith(pattern) {
  return shipped.filter(({ text }) => pattern.test(text)).map(({ file }) => file);
}

test("no shipped page offers a sample mode", () => {
  assert.ok(shipped.length > 100, "the page sources were not found");
  assert.deepEqual(filesWith(/data-(data-)?mode="sample"/), []);
  assert.deepEqual(filesWith(/mode=sample/), []);
  assert.deepEqual(filesWith(/switchToSample|switchTo(Sample|Live)Preview/), []);
  assert.deepEqual(filesWith(/\bSAMPLE_[A-Z_]+\b/), []);
});

test("no shipped page contains a former sample record", () => {
  assert.deepEqual(
    filesWith(/prod-aks-0\d|pg-orders-kr|kv-prod-kr|prod-core-kr|INC-2026-\d+|HIL-88\d\d/),
    [],
  );
});

test("the data mode is live whatever the address or the browser says", () => {
  const nav = fs.readFileSync(path.join(ROOT, "assets/js/shell/01-nav-and-chrome.js"), "utf8");
  assert.doesNotMatch(nav, /consoleMode|data-console-mode/);
  assert.doesNotMatch(nav, /(local|session)Storage[^\n]*(data-?mode|sample)/i);
});

test("a chat proposal never claims that a safeguard is confirmed", () => {
  const dir = path.join(ROOT, "assets/js/chat-engine");
  const scripts = fs.readdirSync(dir).filter((name) => name.endsWith(".js"));
  assert.ok(scripts.length > 0);
  for (const name of scripts) {
    const script = fs.readFileSync(path.join(dir, name), "utf8");
    assert.doesNotMatch(script, /7\/7|검증된 역방향|영수증 확인됨|검증 롤백/, name);
    // Chat has no safeguard card. One that comes back must show the state of each safeguard.
    if (/proposal\.safeguards/.test(script)) assert.match(script, /safeguard_states/, name);
  }
});
