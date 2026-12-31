// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// An open screen must follow a changed resource, and a change that comes at a bad moment must not get lost.
"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const JS = fs.readFileSync(path.join(__dirname, "..", "assets/js/shell/04e-resource-fresh.js"), "utf8");

function page() {
  const heard = {};
  const clock = { now: 1_000_000 };
  const marks = [];
  const context = {
    window: { addEventListener: (name, run) => { heard[name] = run; }, fdaiV1Humanize: { timestamp: (iso) => `at ${iso}` } },
    document: { hidden: false, addEventListener: (name, run) => { heard[name] = run; }, querySelectorAll: () => marks },
    FdaiParts: { drawer: { freshen: async () => true } },
    Date: class extends Date { static now() { return clock.now; } },
  };
  vm.runInNewContext(JS, context);
  const pulse = async (version, checked) => {
    clock.now += 4000;
    heard["fdai:live-pulse"]({ detail: { inventory_version: version, states_checked_epoch_ms: checked } });
    await new Promise(setImmediate);
  };
  return { fresh: context.window.FdaiFresh, pulse, clock, marks, document: context.document, wake: async () => { heard.visibilitychange(); await new Promise(setImmediate); } };
}

test("a screen is read once for every version, also for the first one", async () => {
  const p = page();
  let reads = 0;
  p.fresh.on(async () => { reads += 1; });
  await p.pulse("1");
  await p.pulse("1");
  assert.equal(reads, 1);
  await p.pulse("2");
  await p.pulse("2");
  assert.equal(reads, 2);
});

test("a change is not lost while the screen is busy, fails, or is in the background", async () => {
  const p = page();
  const answers = [false, new Error("offline"), true];
  let reads = 0;
  p.fresh.on(async () => { const a = answers[reads]; reads += 1; if (a instanceof Error) throw a; return a; }, { every: 4000 });
  await p.pulse("1");
  await p.pulse("1");
  await p.pulse("1");
  await p.pulse("1");
  assert.equal(reads, 3, "it is tried until it was drawn");
  p.document.hidden = true;
  await p.pulse("2");
  assert.equal(reads, 3);
  p.document.hidden = false;
  await p.wake();
  assert.equal(reads, 4, "it is drawn when the person comes back");
});

test("changes that follow each other quickly are read together", async () => {
  const p = page();
  let reads = 0;
  p.fresh.on(async () => { reads += 1; }, { every: 30000 });
  for (let n = 1; n <= 8; n += 1) await p.pulse(String(n));
  assert.equal(reads, 1);
  await p.pulse("8");
  await p.pulse("8");
  assert.equal(reads, 2, "the last change is still drawn");
});

test("the time of the last read follows the pulse and never goes back", async () => {
  const p = page();
  const mark = { dataset: { stateChecked: "2026-01-01T00:00:10.000Z" }, textContent: "first" };
  p.marks.push(mark);
  await p.pulse("1", Date.parse("2026-01-01T00:00:05Z"));
  assert.equal(mark.textContent, "first");
  await p.pulse("1", Date.parse("2026-01-01T00:00:25Z"));
  assert.equal(mark.textContent, "at 2026-01-01T00:00:25.000Z");
});
