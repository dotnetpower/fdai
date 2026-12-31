// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1
//
// One scale of text sizes and corners for every Console Web style sheet.
//   node console_rs/tests/look_scale.cjs          lists values outside the scale
//   node console_rs/tests/look_scale.cjs --fix    moves them to the nearest step (also after a merge)
// look_scale.test.cjs runs the same list, so a new value outside the scale fails the test.
"use strict";
const fs = require("node:fs");
const path = require("node:path");

const ROOT = path.resolve(__dirname, "..");
const TEXT = [12, 13, 14, 16, 24, 30];
// 0 to 2: thin bars. 4: badges. 6: buttons, fields, chips. 8: cards. 12: floating panels. 999: round.
const CORNER = [0, 1, 2, 4, 6, 8, 12, 999];
// Documents with a look of their own: the Teams tab and pages outside the Console shell.
const OUTSIDE = ["templates/teams/", "templates/access_required.css", "templates/setup/"];

function sheets(dir = ROOT, found = []) {
  const from = dir === ROOT ? ["templates", "assets/css"].map((d) => path.join(ROOT, d)) : [dir];
  for (const base of from) {
    for (const entry of fs.readdirSync(base, { withFileTypes: true })) {
      const file = path.join(base, entry.name);
      if (entry.isDirectory()) sheets(file, found);
      else if (entry.name.endsWith(".css") && !OUTSIDE.some((o) => path.relative(ROOT, file).startsWith(o))) found.push(file);
    }
  }
  return found;
}

function textStep(px, bold) {
  if (px < 12.25) return 12;
  if (px < 13.75) return 13;
  if (px < 14.75) return 14;
  if (px < 15.75) return bold ? 16 : 14;
  if (px < 19.5) return 16;
  if (px < 25) return 24;
  return px <= 32 ? 30 : px;
}
function cornerStep(px) {
  if (px <= 2 || px >= 99) return px > 2 ? 999 : Math.round(px);
  if (px < 5) return 4;
  if (px < 8) return 6;
  if (px <= 10) return 8;
  return 12;
}

/** The sheet with every size on the scale, and the values that were not. */
function onScale(css) {
  const off = [];
  const line = (at) => css.slice(0, at).split("\n").length;
  // Blocks without a nested block: a rule with its declarations. The larger text a person chose stays free.
  const out = css.replace(/([^{}]*)\{([^{}]*)\}/g, (all, selector, body, at) => {
    if (/data-font-scale/.test(selector)) return all;
    const bold = /font-weight:\s*(6|7|8)\d\d/.test(body);
    const fixed = body
      .replace(/(font-size:\s*)([\d.]+)px/g, (hit, head, px) => {
        const step = textStep(Number(px), bold);
        if (step === Number(px)) return hit;
        off.push({ line: line(at + selector.length), value: hit.trim() });
        return `${head}${step}px`;
      })
      .replace(/(border(?:-[a-z]+)*-radius:\s*)([^;}]+)/g, (hit, head, value) => {
        const next = value.replace(/(?<![\w.-])([\d.]+)px/g, (one, px) => `${cornerStep(Number(px))}px`);
        if (next === value || /calc|%/.test(value)) return hit;
        off.push({ line: line(at + selector.length), value: hit.trim() });
        return head + next;
      });
    return `${selector}{${fixed}}`;
  });
  return { css: out, off };
}

module.exports = { TEXT, CORNER, sheets, onScale };

if (require.main === module) {
  const fix = process.argv.includes("--fix");
  let count = 0;
  for (const file of sheets()) {
    const { css, off } = onScale(fs.readFileSync(file, "utf8"));
    count += off.length;
    if (fix && off.length) fs.writeFileSync(file, css);
    else off.forEach((o) => console.log(`${path.relative(ROOT, file)}:${o.line} ${o.value}`));
  }
  console.log(fix ? `${count} values moved to the scale` : `${count} values outside the scale`);
  process.exit(!fix && count ? 1 : 0);
}
