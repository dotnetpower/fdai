// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Every screen of the menu uses the shared parts, or screens_without_parts.json says why not.
// A new screen without them fails here, and a finished one has to leave that list.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { plan } = require("./check_screen.cjs");

const ROOT = path.join(__dirname, "..");
const WITHOUT = JSON.parse(fs.readFileSync(path.join(__dirname, "screens_without_parts.json"), "utf8"));
const CATALOG = JSON.parse(fs.readFileSync(path.join(ROOT, "../config/console-menu-catalog.json"), "utf8"));

function pages(dir) {
  return fs.readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const full = path.join(dir, entry.name);
    return entry.isDirectory() ? pages(full) : entry.name.endsWith(".html") ? [fs.readFileSync(full, "utf8")] : [];
  });
}

const SECTIONS = new Map(pages(path.join(ROOT, "templates")).flatMap((html) =>
  Array.from(html.matchAll(/<section\b[^>]*\bdata-panel-id="([^"]+)"[^>]*>/g), ([tag, id]) => [id, tag])));
const SCREENS = CATALOG.panels.map((p) => p.id).filter((id) => SECTIONS.has(id) && !(id in CATALOG.panel_aliases));
const usesParts = (id) => /\bdata-parts\b/.test(SECTIONS.get(id));

test("the menu screens are found in the templates", () => {
  assert.ok(SCREENS.length > 60, `only ${SCREENS.length}`);
});

test("a screen without the shared parts is listed with its reason", () => {
  assert.deepEqual(SCREENS.filter((id) => !usesParts(id) && !WITHOUT[id]), [],
    "put data-parts on the panel and build it with FdaiParts, see .github/skills/console-ui-ux/SKILL.md");
  Object.entries(WITHOUT).forEach(([id, why]) => assert.match(why, /^(own layout|waiting): \S/, id));
});

test("a screen that now uses the shared parts has left the list", () => {
  assert.deepEqual(Object.keys(WITHOUT).filter((id) => !SCREENS.includes(id) || usesParts(id)), [], "remove it from screens_without_parts.json");
});

test("one command covers functions, panels, languages, phone width and themes", () => {
  const { steps, unknown } = plan(["workflow-builder,resources,no-such-screen", "--out", "/unused", "--data", "http://127.0.0.1:1"]);
  assert.deepEqual(unknown, ["no-such-screen"]);
  const lines = steps.map(([, args]) => args.map((a) => path.basename(a)).join(" "));
  for (const round of [["lite", "resources"], ["round_two", "workflow-builder"]]) {
    for (const want of [`_features_browser.check.cjs --screen ${round[1]}`, `_drawers_browser.check.cjs --screen ${round[1]}`, `${round[1]} --lang en`, `${round[1]} --width 390`, `${round[1]} --data`]) {
      assert.ok(lines.some((l) => l.startsWith(round[0]) && l.includes(want)), `${round[0]} ${want}`);
    }
  }
  assert.ok(lines.some((l) => l.startsWith("screen_look.cjs")));
});
