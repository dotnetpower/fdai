// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

/* Names of buttons and levels, and the way to write a moment, are the same on every screen. */
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { KEEPS_KEYS, files, differences } = require("./screen_words.cjs");
const { sharedTime } = require("./shared_time.cjs");

const ROOT = path.join(__dirname, "..");
const each = (find) => files().flatMap((file) => find(fs.readFileSync(file, "utf8"), path.relative(ROOT, file)));

test("one word for one thing on every screen", () => {
  const found = files().filter((file) => !KEEPS_KEYS.test(file))
    .flatMap((file) => differences(fs.readFileSync(file, "utf8")).map(([no, , now]) => `${path.relative(ROOT, file)}:${no} ${now.trim().slice(0, 120)}`));
  assert.deepEqual(found, [], "run: node console_rs/tests/screen_words.cjs --fix");
});

// A calendar key, a chart axis, a file name or a request is not a moment that a person reads.
const OWN_DATE = {
  "assets/js/shell/04g-time.js": 1,
  "templates/access_required.html": 1,
  "templates/chat/scripts/01-chat-api_parts/part01.js": 4,
  "templates/evidence/scripts/01-safe-tone_parts/part01.js": 1,
  "templates/evidence/scripts/03-draw-table-header.js": 1,
  "templates/evidence/scripts/records/04-operations-report.js": 1,
  "templates/governance/scripts/rules/01-core.js": 2,
  "templates/governance/scripts/rules/07-lists.js": 1,
  "templates/operations/scripts/19-live-board.js": 1,
  "templates/operations/scripts/21-change-screens.js": 4,
  "templates/operations/scripts/21b-change-registration.js": 1,
  "templates/operations/scripts/23-change-history.js": 2,
  "templates/overview/scripts/12-dashboard-home.js": 4,
  "templates/overview/scripts/14-llm-cost.js": 2,
  "templates/overview/scripts/15-operating-outcomes.js": 1,
  "templates/overview/scripts/16-cost-governance.js": 1,
  "templates/settings/scripts/01-settings-ids.js": 1,
  "templates/settings/scripts/06-arm-provision-and-t1-probe.js": 1,
  "templates/settings/scripts/07-provision-and-delivery_parts/part01.js": 2,
};

test("a moment is written by window.fdaiTime", () => {
  const found = each((text, file) => {
    // Numbers also have toLocaleString; a date gives itself away by its parts or by `new Date(...)`.
    const own = text.match(/new Intl\.DateTimeFormat\([^)]*(?:month|day|hour|Style)|\.toLocale(?:Date|Time)String\(|new Date\([^()]*(?:\([^()]*\)[^()]*)*\)\.toLocaleString\(/g) || [];
    return own.length > (OWN_DATE[file] || 0) ? [`${file}: ${own.length}, known ${OWN_DATE[file] || 0}`] : [];
  });
  assert.deepEqual(found, [], "use window.fdaiTime.short, exact, clock, recent, day, span or ago");
});

test("the shared time in both languages and both zones", () => {
  const now = Date.parse("2027-01-01T03:00:00Z");
  const ko = sharedTime({ now });
  const en = sharedTime({ now, lang: "en", zone: "UTC" });
  const at = "2026-12-31T16:36:22Z";
  assert.equal(ko.short(at), "1월 1일 01:36");
  assert.equal(ko.exact(at), "1월 1일 01:36:22");
  assert.equal(ko.clock(at), "01:36:22");
  assert.equal(ko.recent(at), "01:36:22");
  assert.equal(ko.recent("2026-12-30T16:36:22Z"), "12월 31일 01:36");
  assert.equal(ko.day(at), "1월 1일");
  assert.equal(ko.span(at, "2026-12-31T17:10:00Z"), "1월 1일 01:36 ~ 02:10");
  assert.equal(ko.span("2026-12-30T16:36:22Z", at), "12월 31일 01:36 ~ 1월 1일 01:36");
  assert.equal(ko.ago("2027-01-01T02:57:00Z"), "3분 전");
  assert.equal(ko.short("2026-05-01T00:00:00Z"), "2026년 5월 1일 09:00", "the year of a moment far away");
  assert.equal(en.short(at), "Dec 31, 16:36 UTC");
  assert.equal(en.exact("2026-05-01T00:00:00Z"), "May 1, 2026, 00:00:00 UTC");
  assert.equal(en.ago("2026-12-30T03:00:00Z"), "2 d ago");
  for (const none of [null, undefined, "", "soon"]) assert.equal(ko.short(none), "");
});
