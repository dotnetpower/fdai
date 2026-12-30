// Copyright (c) 2026 FDAI contributors
// SPDX-License-Identifier: BUSL-1.1

// Static contract of the shared parts: few text sizes, few width steps, and one list of files on both sides.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { problemsIn } = require("./drawer_contract.cjs");

const read = (rel) => fs.readFileSync(path.join(__dirname, "..", rel), "utf8");
const CSS = read("assets/css/fdai-console-parts.css").replace(/\/\*[\s\S]*?\*\//g, "");
const JS = read("assets/js/shell/04b-parts.js") + read("assets/js/shell/04c-canvas.js");

test("text sizes come from the six tokens", () => {
  const tokens = Object.fromEntries(Array.from(CSS.matchAll(/--fp-text-([\w-]+):\s*(\d+)px/g), (m) => [m[1], Number(m[2])]));
  assert.deepEqual(Object.values(tokens).sort((a, b) => a - b), [12, 13, 14, 16, 24, 30]);
  Array.from(CSS.matchAll(/font-size:\s*([^;}]+)/g), (m) => m[1].trim())
    .forEach((size) => assert.match(size, /^var\(--fp-text-[\w-]+\)$/, `font-size: ${size}`));
});

test("only the three width steps are used", () => {
  const steps = Array.from(CSS.matchAll(/@(?:container|media)\s*\((?:max|min)-width:\s*(\d+)px\)/g), (m) => Number(m[1]));
  assert.deepEqual([...new Set(steps)].sort((a, b) => a - b), [680, 940, 1100]);
});

test("colours come from the theme tokens, except the text on the solid badge", () => {
  const literal = CSS.split("\n").filter((l) => /#[0-9a-f]{3,8}\b|rgba?\(/i.test(l));
  assert.ok(literal.length > 0 && literal.every((l) => l.includes("--fp-critical-text")), literal.join("\n"));
  assert.doesNotMatch(CSS, /border-(?:left|top):\s*[2-9]\d*px|dashed/);
});

test("every class the script writes has a style", () => {
  const all = CSS + read("assets/css/fdai-console-shared.css");
  const used = new Set(Array.from(JS.matchAll(/["'` ]((?:fp|ov-dr)-[a-z][\w-]*)/g), (m) => m[1]).filter((c) => !c.endsWith("-")));
  assert.ok(used.size > 30, String(used.size));
  assert.deepEqual([...used].filter((c) => !new RegExp(`\\.${c}(?![\\w-])`).test(all)), []);
});

test("parts never build markup from text", () => {
  assert.doesNotMatch(JS, /innerHTML|insertAdjacentHTML|outerHTML/);
});

test("the binary and the reload mode serve the same files", () => {
  const rust = read("src/assets.rs");
  assert.match(rust, /include_str!\("\.\.\/assets\/js\/shell\/04b-parts\.js"\)/);
  assert.match(rust, /include_str!\("\.\.\/assets\/js\/shell\/04b-parts\.js"\),\n\s*include_str!\("\.\.\/assets\/js\/shell\/04c-canvas\.js"\)/);
  assert.match(read("assets/js/fdai-console-shell.js"), /shell\/04-panels-and-settings\.js \*\/\n\/\* @include: js\/shell\/04b-parts\.js \*\/\n\/\* @include: js\/shell\/04c-canvas\.js/);
  assert.match(rust, /asset_text\("css\/fdai-console-parts\.css", PARTS_CSS\)/);
});

test("the panel reader reports what a reader would stumble over", () => {
  const good = { title: "외부에서 접속할 수 있는 저장소", prose: "외부에서 접속할 수 있는 저장소\n요약\n공용 접속이 켜져 있어 인터넷에서 파일 목록을 볼 수 있습니다.", loading: 0, sections: [{ title: "요약", body: "공용 접속이 켜져 있습니다." }], next: true, deadLinks: [], small: [], overflow: false };
  assert.deepEqual(problemsIn(good, { needsNext: true }), []);
  assert.deepEqual(problemsIn(null), ["no detail panel is open"]);
  const bad = { ...good, prose: `${good.prose} undefined blindspot_unknown`, sections: [{ title: "왜 그런가요?", body: "" }], next: false };
  assert.equal(problemsIn(bad, { needsNext: true, lang: "en", expect: ["INC-1"] }).length, 7);
});
