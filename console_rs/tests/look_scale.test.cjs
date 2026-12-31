// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { sheets, onScale } = require("./look_scale.cjs");

test("text sizes and corners of every screen are steps of one scale", () => {
  const off = sheets().filter((file) => { const text = fs.readFileSync(file, "utf8"); return onScale(text).off.length > 0; });
  assert.deepEqual(off.map((file) => path.relative(path.join(__dirname, ".."), file)), [], "run: node console_rs/tests/look_scale.cjs --fix");
});
