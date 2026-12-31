// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Parts that every screen shares by copy or by call. A screen that brings its own is a difference that people see.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");

const ROOT = path.join(__dirname, "..");
const files = (dir) => fs.readdirSync(path.join(ROOT, dir), { recursive: true, encoding: "utf8" })
  .map((name) => path.join(dir, name).replaceAll("\\", "/"))
  .filter((name) => /\.(js|html)$/.test(name) && !/components/.test(name));
const read = (name) => fs.readFileSync(path.join(ROOT, name), "utf8");

test("the detail drawer has the same head on every screen: title, state below it, close button", () => {
  const heads = new Map();
  for (const name of ["agents", "evidence", "governance", "labs", "operations", "overview", "settings"]) {
    const page = read(`templates/${name}.html`);
    const panel = page.indexOf('id="fdaiDrawerPanel"');
    assert.ok(panel > 0, name);
    const head = page.slice(page.indexOf("<div class=\"drawer-head", panel), page.indexOf('<div class="drawer-body"', panel));
    heads.set(head, [...(heads.get(head) || []), name]);
  }
  assert.equal(heads.size, 1, `different heads: ${[...heads.values()].map((names) => names.join("+")).join(" / ")}`);
});

test("only the shared part draws the message after an action", () => {
  const own = [...files("assets/js"), ...files("templates")].filter((name) => name !== "assets/js/shell/04i-toast.js")
    .filter((name) => /(?:className|class|id)\s*=\s*["'`](?:[\w -]*[ -])?(?:fdaiToast|\w*(?<!Job)Toast|(?!cs-job-)[\w-]*toast)["'` ]/.test(read(name)) && !/ovLlmCsvNotice/.test(read(name)));
  assert.deepEqual(own, [], "use window.fdaiToast(text)");
});
